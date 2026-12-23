//! ZORA: okno programu.
//!
//! Okno beží s právami prihláseného konta a stránke v ňom dovolí iba príkazy nižšie. Ten istý súbor
//! spustený cez UAC je skrytá časť s právami správcu, pozri `zora-helper`.

// V hotovom programe sa vedľa okna neotvorí čierne okno príkazového riadka.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Mimo Windows niet čo meniť, časti na to určené tam preveria iba skúšky.
#![cfg_attr(not(windows), allow(dead_code))]

mod apps;
mod log;
mod profiles;
mod program;
mod programs;
mod run;
mod suggestion;
mod unattended;
mod view;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::ipc::Channel;
use tauri::{Manager, State, WebviewWindow, WindowEvent};
use zora_core::audit::Page;
use zora_core::catalog::{Catalog, Setting, embedded};
use zora_core::choice::{Choice, choose};
use zora_core::drive::Form;
use zora_core::programs::{embedded as embedded_programs, separate};
use zora_core::secret::Secret;

use profiles::{Draft, Listed, Opened, Saved, Shelf};
use program::Program;
use run::{Host, Progress, Summary, UndoPlan};
use suggestion::Suggestion;
use view::{Finding, Overview};

/// Čo okno práve robí.
#[derive(Default)]
struct Work {
    /// Kam sa hlási priebeh; kým tu niečo je, práca beží.
    progress: Mutex<Option<Channel<Progress>>>,
    /// Posledný záznam pre človeka.
    log: Mutex<Option<PathBuf>>,
    /// Či posledný beh potrebuje reštart. Bez toho sa reštartovať nedá.
    restart: Mutex<bool>,
    /// Človek zrušil sťahovanie programov.
    stop: AtomicBool,
}

/// Prácu ukončí, aj keby skončila inak, než sa čakalo.
struct Busy<'a>(&'a Work);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        *open(&self.0.progress) = None;
    }
}

/// Zámok sa nepokazí ani vtedy, keď vlákno s ním spadlo: vnútri je vždy celá hodnota.
fn open<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Work {
    /// Naraz beží najviac jedna práca, nech si stránka vypýta čokoľvek.
    fn begin(&self, progress: &Channel<Progress>) -> Result<Busy<'_>, String> {
        let mut current = open(&self.progress);
        if current.is_some() {
            return Err("ZORA ešte pracuje. Počkaj, kým skončí.".to_owned());
        }
        *current = Some(progress.clone());
        *open(&self.restart) = false;
        self.stop.store(false, Ordering::Relaxed);
        Ok(Busy(self))
    }

    /// Či okno musí ostať otvorené. Ak áno, povie človeku prečo.
    fn keeps_open(&self) -> bool {
        let current = open(&self.progress);
        if let Some(progress) = &*current {
            let _ = progress.send(Progress::Stay);
        }
        current.is_some()
    }

    fn finish(&self, summary: Result<Summary, String>) -> Result<Summary, String> {
        let summary = summary?;
        open(&self.log).clone_from(&summary.file);
        *open(&self.restart) = summary.restart.is_some();
        Ok(summary)
    }

    /// Reštartuje cez `act`, ak si to posledný beh žiada a nič nebeží. Kým sa o tom rozhoduje, nová
    /// práca sa nezačne.
    fn allow_restart(&self, act: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let working = open(&self.progress);
        if working.is_some() || !*open(&self.restart) {
            return Err("Reštart teraz netreba.".to_owned());
        }
        act()
    }
}

/// Zoznam volieb, ktorý okno ukáže hneď po otvorení. Počítača sa pritom nedotkne.
#[tauri::command]
fn overview(overview: State<'_, Overview>) -> Overview {
    overview.inner().clone()
}

// Ostatné príkazy bežia mimo vlákna okna, takže okno pri nich nezamrzne.

/// Zistí skutočný stav volieb a posúdi, čo človek napísal. Heslo na to netreba, stránka ho ani
/// neposiela.
#[tauri::command(async)]
fn inspect(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    choices: Vec<Choice>,
    drive: Option<Form>,
) -> Result<Vec<Finding>, String> {
    let look = |_: zora_helper::Session<'_>, host: &Host<'_>| {
        view::inspect(
            &catalog,
            host.words.system,
            &host.shop,
            &host.cleanup,
            choices,
            drive.as_ref(),
        )
    };
    program.with(&catalog, 0, look)?
}

/// Nastaví vybrané voľby, nainštaluje vybrané programy a odoberie vybrané aplikácie. Stránka sa predtým
/// opýta človeka. Heslo prijíma jedine tento príkaz.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)] // každý údaj od stránky má byť vymenovaný
fn apply(
    window: WebviewWindow,
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    choices: Vec<Choice>,
    drive: Option<Form>,
    password: Secret,
    progress: Channel<Progress>,
) -> Result<Summary, String> {
    let _busy = work.begin(&progress)?;
    let send = |message| {
        let _ = progress.send(message);
    };
    let done = program.with(&catalog, owner(&window), |mut session, host| {
        let (programs, choices) = separate(host.shop.programs, choices)?;
        let (apps, choices) = zora_core::apps::separate(host.cleanup.apps, choices)?;
        let mut settings = choose(host.words.system, &catalog.settings, &choices)?;
        program::with_drive(&mut session, &mut settings, drive.as_ref(), password)?;
        let settings: Vec<&Setting> = settings.iter().collect();
        run::set(
            session, &settings, &programs, &apps, host, &work.stop, &send,
        )
    });
    work.finish(done?)
}

/// Zruší sťahovanie programov. Čo sa už inštaluje, to sa dokončí.
#[tauri::command]
fn stop(work: State<'_, Work>) {
    work.stop.store(true, Ordering::Relaxed);
}

/// Ktoré programy by sa odinštalovali. Iba číta.
#[tauri::command(async)]
fn added(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    program.with(&catalog, 0, |_, host| programs::removal(&host.shop))?
}

/// Odinštaluje programy, ktoré pridala ZORA. Ktoré to sú, určuje záznam na počítači, nie stránka.
#[tauri::command(async)]
fn uninstall(
    window: WebviewWindow,
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    progress: Channel<Progress>,
) -> Result<Summary, String> {
    let _busy = work.begin(&progress)?;
    let send = |message| {
        let _ = progress.send(message);
    };
    let done = program.with(&catalog, owner(&window), |session, host| {
        run::uninstall(session, host, &send)
    });
    work.finish(done?)
}

/// Ktoré aplikácie by sa kontu vrátili. Iba číta.
#[tauri::command(async)]
fn removed(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    program.with(&catalog, 0, |_, host| {
        let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
        apps::plan(&host.cleanup, data)
    })?
}

/// Vráti kontu aplikácie, ktoré mu ZORA odobrala. Ktoré to sú, určuje záznam konta, nie stránka.
#[tauri::command(async)]
fn restore(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    progress: Channel<Progress>,
) -> Result<Summary, String> {
    let _busy = work.begin(&progress)?;
    let send = |message| {
        let _ = progress.send(message);
    };
    work.finish(program.with(&catalog, 0, |_, host| run::restore(host, &send))?)
}

/// Čo by vrátenie posledného behu urobilo. Iba číta.
#[tauri::command(async)]
fn last(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    program.with(&catalog, 0, |session, host| {
        run::undo_plan(&session, host.words, |time| program::local_time(Some(time)))
    })
}

/// Vráti posledný beh. Ktorý to je, určuje záznam na počítači, nie stránka. S `close` ho po pokuse
/// uzavrie, aj keď sa niečo vrátiť nepodarilo.
#[tauri::command(async)]
fn undo(
    window: WebviewWindow,
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    close: bool,
    progress: Channel<Progress>,
) -> Result<Summary, String> {
    let _busy = work.begin(&progress)?;
    let send = |message| {
        let _ = progress.send(message);
    };
    let done = program.with(&catalog, owner(&window), |session, host| {
        run::undo(session, close, host, &send)
    });
    work.finish(done?)
}

/// Ukáže posledný záznam v Prieskumníkovi. Ktorý to je, určuje program, nie stránka.
#[tauri::command(async)]
fn show_log(work: State<'_, Work>) -> Result<(), String> {
    let file = open(&work.log).clone();
    show(&file.ok_or("Záznam ešte nie je.")?)
}

/// Uložené profily vedľa programu a v profile konta.
#[tauri::command(async)]
fn profiles(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
) -> Result<Vec<Listed>, String> {
    program.with(&catalog, 0, |_, host| profiles::list(host))
}

/// Prečíta profil. Nič nenastaví, výber zmení až stránka.
#[tauri::command(async)]
fn load_profile(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    shelf: Shelf,
    name: String,
) -> Result<Opened, String> {
    program.with(&catalog, 0, |_, host| {
        profiles::load(host, shelf, &name, &catalog.settings)
    })?
}

/// Uloží výber do profilu.
#[tauri::command(async)]
fn save_profile(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    draft: Draft,
) -> Result<Saved, String> {
    program.with(&catalog, 0, |_, host| {
        profiles::save(host, draft, &catalog.settings)
    })?
}

/// Návrh pre tento počítač a jeho prehľad. Iba číta, výber zmení až stránka.
#[tauri::command(async)]
fn audit(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<Suggestion, String> {
    program.with(&catalog, 0, |_, host| {
        let system = host.words.system;
        suggestion::suggest(&(host.about)(), &catalog.settings, system, &host.cleanup)
    })?
}

/// Otvorí jedno z troch miest v Nastaveniach Windows. Adresu pozná iba program.
#[tauri::command(async)]
fn open_settings(page: Page) -> Result<(), String> {
    program::open_settings(page)
}

/// Reštartuje počítač po behu, ktorý to potrebuje. Stránka sa predtým opýta človeka.
#[tauri::command(async)]
fn restart(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
) -> Result<(), String> {
    work.allow_restart(|| {
        program.with(&catalog, 0, |_, host| {
            // Iné okno ZORY môže práve pracovať.
            let _lock = run::lock(host)?;
            program::restart()
        })?
    })
}

#[cfg(windows)]
fn show(file: &std::path::Path) -> Result<(), String> {
    zora_win::shell::show_file(file).map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn show(_: &std::path::Path) -> Result<(), String> {
    Err("Prieskumník je iba vo Windows.".to_owned())
}

/// Značka okna, ktorému má patriť otázka UAC. Bez nej by mohla ostať schovaná.
#[cfg(windows)]
fn owner(window: &WebviewWindow) -> isize {
    window.hwnd().map_or(0, |handle| handle.0 as isize)
}

#[cfg(not(windows))]
fn owner(_: &WebviewWindow) -> isize {
    0
}

/// Prvé zo všetkého: skrytá časť sa okna ani jeho knižníc nesmie dotknúť. Keď program pokračovať
/// nemá, vráti kód, s ktorým má skončiť.
#[cfg(windows)]
fn prepare() -> Result<zora_helper::windows::Window, ExitCode> {
    use zora_helper::windows::{Start, start};

    let refused = match start() {
        Ok(Start::Helper(code)) => return Err(code),
        Ok(Start::Window(window)) if unattended::wanted() => return Ok(window),
        Ok(Start::Window(window)) => match window.may_show() {
            Ok(()) => return Ok(window),
            Err(reason) => reason,
        },
        Err(reason) => reason,
    };
    show_error(&refused);
    Err(ExitCode::FAILURE)
}

/// Program nemá konzolu, chybu treba ukázať v okienku. Pri behu bez otázok by naň nemal kto kliknúť,
/// tam stačí návratový kód.
#[cfg(windows)]
fn show_error(text: &str) {
    if !unattended::wanted() {
        zora_helper::windows::show_message(text);
    }
}

#[cfg(not(windows))]
fn show_error(text: &str) {
    eprintln!("ZORA: {text}");
}

fn main() -> ExitCode {
    // Hodnota žije do konca programu, dovtedy sa jeho súbor nedá vymeniť.
    #[cfg(windows)]
    let window = match prepare() {
        Ok(window) => window,
        Err(code) => return code,
    };
    let lists = (embedded(), embedded_programs(), zora_core::apps::embedded());
    let (Ok(catalog), Ok(list), Ok(apps)) = lists else {
        show_error("Zabudovaný katalóg je chybný. Stiahni si ZORU znova.");
        return ExitCode::FAILURE;
    };
    let program = Program {
        #[cfg(windows)]
        window,
        list,
        apps,
    };
    if unattended::wanted() {
        return unattended::run(&program, &catalog);
    }
    let access = program.folder_access();
    let programs = &program.list.programs;
    let problem = program.account_problem();
    let choice = view::overview(&catalog, programs, &program.apps, &access, problem);
    let result = tauri::Builder::default()
        .manage(choice)
        .manage(catalog)
        .manage(program)
        .manage(Work::default())
        .invoke_handler(tauri::generate_handler![
            overview,
            inspect,
            apply,
            last,
            undo,
            stop,
            added,
            uninstall,
            removed,
            restore,
            show_log,
            profiles,
            load_profile,
            save_profile,
            audit,
            open_settings,
            restart
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Work>().keeps_open()
            {
                api.prevent_close();
            }
        })
        .setup(|app| Ok(open_window(app)?))
        .run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error(&format!("Okno sa nepodarilo otvoriť: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Otvorí okno. WebView2 má svoje súbory v priečinku ZORY, aby po nej v profile konta ostal jediný.
fn open_window(app: &tauri::App) -> tauri::Result<()> {
    for config in &app.config().app.windows {
        // Napísané texty si WebView2 nemá pamätať: nedopĺňa polia a z behu nič neukladá.
        let window = tauri::WebviewWindowBuilder::from_config(app, config)?
            .general_autofill_enabled(false)
            .incognito(true);
        #[cfg(windows)]
        let window = match zora_helper::windows::data_folder() {
            Ok(folder) => window.data_directory(folder.join("WebView2")),
            Err(_) => window,
        };
        window.build()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
