//! ZORA: okno programu.
//!
//! Okno beží s právami prihláseného konta a stránke v ňom dovolí iba príkazy nižšie. Ten istý súbor
//! spustený cez UAC je skrytá časť s právami správcu, pozri `zora-helper`.

// V hotovom programe sa vedľa okna neotvorí čierne okno príkazového riadka.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Mimo Windows niet čo meniť, časti na to určené tam preveria iba skúšky.
#![cfg_attr(not(windows), allow(dead_code))]

mod apps;
mod comparison;
mod diary;
mod log;
mod profiles;
mod program;
mod programs;
mod report;
mod run;
mod site;
mod startup;
mod steps;
mod suggestion;
mod unattended;
mod updates;
mod view;
mod watch;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::ipc::Channel;
use tauri::webview::PageLoadEvent;
use tauri::{Manager, RunEvent, State, WebviewWindow, WindowEvent};
use zora_core::audit::Page;
use zora_core::browsers::typed_links;
use zora_core::catalog::{Catalog, Setting, embedded};
use zora_core::choice::{Choice, choose};
use zora_core::drive::Form;
use zora_core::programs::separate;
use zora_core::secret::Secret;
use zora_core::startup::Item;

use diary::Activity;
use profiles::{Draft, Listed, Opened, Saved, Shelf};
use program::Program;
use run::{Host, Progress, Summary, UndoPlan};
use site::Site;
use startup::StartupView;
use suggestion::Suggestion;
use updates::Forbidden;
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
    /// Naposledy prezeraná správa pre vývojára a poznámka, s ktorou vznikla.
    report: Mutex<Option<(String, String)>>,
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
            diary::progress(&Progress::Stay);
            let _ = progress.send(Progress::Stay);
        }
        current.is_some()
    }

    fn finish(&self, summary: Result<Summary, String>) -> Result<Summary, String> {
        let summary = summary?;
        diary::finished(&summary);
        open(&self.log).clone_from(&summary.file);
        *open(&self.restart) = summary.restart.is_some();
        Ok(summary)
    }

    /// Či nič nebeží a posledný beh nečaká na reštart. Iba vtedy sa smie zisťovať nová verzia.
    fn is_idle(&self) -> bool {
        open(&self.progress).is_none() && !*open(&self.restart)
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

/// Texty, ktoré človek napísal do polí. Do denníka sa nedostanú ani v chybe. Heslo tu nie je.
fn typed(choices: &[Choice], drive: Option<&Form>) -> Vec<String> {
    let texts = choices.iter().flat_map(|choice| {
        let text = choice.text.clone();
        text.into_iter()
            .flat_map(|text| [typed_links(&text), vec![text]].concat())
    });
    let drive = drive.into_iter().flat_map(|form| {
        let parts = form.path.split('\\').chain(form.user.split(['\\', '@']));
        let whole = [&form.path, &form.user].map(String::clone);
        whole.into_iter().chain(parts.map(ToOwned::to_owned))
    });
    texts.chain(drive).collect()
}

/// Zoznam volieb, ktorý okno ukáže hneď po otvorení. Počítača sa pritom nedotkne.
#[tauri::command]
fn overview(overview: State<'_, Overview>) -> Overview {
    diary::page_lives();
    diary::note("overview: stránka si pýta zoznam volieb");
    let mut overview = overview.inner().clone();
    overview.watch = watch::is_running();
    overview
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
    let typed = typed(&choices, drive.as_ref());
    diary::command("inspect", &typed, || {
        let look = |_: zora_helper::Session<'_>, host: &Host<'_>| {
            view::inspect(
                host.words,
                &host.shop,
                &host.cleanup,
                choices,
                drive.as_ref(),
            )
        };
        let findings = program.with_startup(&catalog, 0, look)??;
        diary::findings(&findings);
        Ok(findings)
    })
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
    let typed = typed(&choices, drive.as_ref());
    diary::command("apply", &typed, || {
        diary::selection(&choices);
        let _busy = work.begin(&progress)?;
        let send = |message| {
            diary::progress(&message);
            let _ = progress.send(message);
        };
        let done = program.with_startup(&catalog, owner(&window), |mut session, host| {
            let (programs, choices) = separate(host.shop.programs, choices)?;
            let (apps, choices) = zora_core::apps::separate(host.cleanup.apps, choices)?;
            let mut settings = choose(host.words.system, host.words.catalog, &choices)?;
            program::with_drive(&mut session, &mut settings, drive.as_ref(), password)?;
            let settings: Vec<&Setting> = settings.iter().collect();
            run::set(
                session, &settings, &programs, &apps, host, &work.stop, &send,
            )
        });
        work.finish(done?)
    })
}

/// Zruší sťahovanie programov. Čo sa už inštaluje, to sa dokončí.
#[tauri::command]
fn stop(work: State<'_, Work>) {
    work.stop.store(true, Ordering::Relaxed);
}

/// Ktoré programy by sa odinštalovali. Iba číta.
#[tauri::command(async)]
fn added(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    diary::command("added", &[], || {
        program.with(&catalog, 0, |_, host| programs::removal(&host.shop))?
    })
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
    diary::command("uninstall", &[], || {
        let _busy = work.begin(&progress)?;
        let send = |message| {
            diary::progress(&message);
            let _ = progress.send(message);
        };
        let done = program.with(&catalog, owner(&window), |session, host| {
            run::uninstall(session, host, &send)
        });
        work.finish(done?)
    })
}

/// Ktoré aplikácie by sa kontu vrátili. Iba číta.
#[tauri::command(async)]
fn removed(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    diary::command("removed", &[], || {
        program.with(&catalog, 0, |_, host| {
            let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
            apps::plan(&host.cleanup, data)
        })?
    })
}

/// Vráti kontu aplikácie, ktoré mu ZORA odobrala. Ktoré to sú, určuje záznam konta, nie stránka.
#[tauri::command(async)]
fn restore(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    progress: Channel<Progress>,
) -> Result<Summary, String> {
    diary::command("restore", &[], || {
        let _busy = work.begin(&progress)?;
        let send = |message| {
            diary::progress(&message);
            let _ = progress.send(message);
        };
        work.finish(program.with(&catalog, 0, |_, host| run::restore(host, &send))?)
    })
}

/// Čo by vrátenie posledného behu urobilo. Iba číta.
#[tauri::command(async)]
fn last(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<UndoPlan, String> {
    diary::command("last", &[], || {
        program.with_startup(&catalog, 0, |session, host| {
            run::undo_plan(&session, host.words, |time| program::local_time(Some(time)))
        })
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
    diary::command("undo", &[], || {
        let _busy = work.begin(&progress)?;
        let send = |message| {
            diary::progress(&message);
            let _ = progress.send(message);
        };
        let done = program.with_startup(&catalog, owner(&window), |session, host| {
            run::undo(session, close, host, &send)
        });
        work.finish(done?)
    })
}

/// Ukáže v Prieskumníkovi posledný záznam alebo správu, inak denník. Čo to je, určuje program, nie
/// stránka.
#[tauri::command(async)]
fn show_log(work: State<'_, Work>) -> Result<(), String> {
    diary::command("show_log", &[], || {
        let file = open(&work.log).clone().filter(|file| file.exists());
        show(&file.or_else(diary::place).ok_or("Záznam ešte nie je.")?)
    })
}

/// Uložené profily vedľa programu a v profile konta.
#[tauri::command(async)]
fn profiles(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
) -> Result<Vec<Listed>, String> {
    diary::command("profiles", &[], || {
        program.with(&catalog, 0, |_, host| profiles::list(host))
    })
}

/// Prečíta profil. Nič nenastaví, výber zmení až stránka.
#[tauri::command(async)]
fn load_profile(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    forbidden: State<'_, Forbidden>,
    shelf: Shelf,
    name: String,
) -> Result<Opened, String> {
    diary::command("load_profile", std::slice::from_ref(&name), || {
        program.with_startup(&catalog, 0, |_, host| {
            let opened = profiles::load(host, shelf, &name, host.words.catalog)?;
            if let Some(on) = opened.diary {
                diary::switch(on);
            }
            forbidden.follow(opened.updates);
            Ok(opened)
        })?
    })
}

/// Uloží výber do profilu.
#[tauri::command(async)]
fn save_profile(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    forbidden: State<'_, Forbidden>,
    draft: Draft,
) -> Result<Saved, String> {
    let typed = [draft.name.clone()];
    diary::command("save_profile", &typed, || {
        program.with(&catalog, 0, |_, host| {
            let updates = host
                .data
                .as_deref()
                .is_none_or(|data| forbidden.is_on(data));
            profiles::save(host, draft, updates, host.words.catalog)
        })?
    })
}

/// Návrh pre tento počítač a jeho prehľad. Iba číta, výber zmení až stránka.
#[tauri::command(async)]
fn audit(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<Suggestion, String> {
    diary::command("audit", &[], || {
        #[cfg(all(windows, feature = "skusobny-pad"))]
        zora_helper::windows::crash_on_purpose("prikaz");
        let made: Suggestion = program.with(&catalog, 0, |_, host| {
            let system = host.words.system;
            suggestion::suggest(&(host.about)(), &catalog.settings, system, &host.cleanup)
        })??;
        let unknown = made.unknown();
        if !unknown.is_empty() {
            diary::note(&format!(
                "o počítači sa nedá zistiť: {}",
                unknown.join(", ")
            ));
        }
        Ok(made)
    })
}

/// Stav pred posledným behom a po ňom. Po reštarte ho najprv zmeria; na počítači nič nezmení.
#[tauri::command(async)]
fn comparison(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
) -> Result<Option<comparison::View>, String> {
    diary::command("comparison", &[], || {
        program.with(&catalog, 0, |_, host| comparison::look(host))
    })
}

/// Programy po štarte: čo sa spúšťa samo a čo s tým. Iba číta.
#[tauri::command(async)]
fn startup_programs(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
) -> Result<StartupView, String> {
    diary::command("startup_programs", &[], || {
        program.with_startup(&catalog, 0, |_, host| {
            diary::startup(&host.startup);
            startup::view(&host.startup)
        })
    })
}

/// Čo Windows hovorí o podpise súboru, ktorý položka spúšťa. Cestu k nemu si nájde program.
#[tauri::command(async)]
fn signature(item: Item) -> Result<&'static str, String> {
    diary::command("signature", &[], || Ok(program::signature(&item)))
}

/// Otvorí jedno zo šiestich miest v Nastaveniach Windows. Adresu pozná iba program.
#[tauri::command(async)]
fn open_settings(page: Page) -> Result<(), String> {
    diary::command("open_settings", &[], || program::open_settings(page))
}

/// Reštartuje počítač po behu, ktorý to potrebuje. Stránka sa predtým opýta človeka.
#[tauri::command(async)]
fn restart(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
) -> Result<(), String> {
    diary::command("restart", &[], || {
        work.allow_restart(|| {
            program.with(&catalog, 0, |_, host| {
                // Iné okno ZORY môže práve pracovať.
                let _lock = run::lock(host)?;
                diary::settle();
                program::restart()
            })?
        })
    })
}

/// Čo človek v okne urobil a chyby v kóde stránky. Iba sa zapíše do denníka, s pevným limitom.
#[tauri::command]
fn note_activity(activity: Activity) {
    diary::activity(&activity);
}

/// Zapne alebo vypne podrobný denník a zapamätá si to pre konto.
#[tauri::command(async)]
fn keep_diary(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    on: bool,
) -> Result<(), String> {
    diary::command("keep_diary", &[], || {
        program.with(&catalog, 0, |_, host| diary::remember(host, on))?
    })
}

/// Zmaže denníky tohto počítača. Stránka sa predtým opýta človeka.
#[tauri::command(async)]
fn clear_diaries(program: State<'_, Program>, catalog: State<'_, Catalog>) -> Result<(), String> {
    diary::command("clear_diaries", &[], || {
        program.with(&catalog, 0, |_, host| diary::clear(host))?
    })
}

/// Zloží správu pre vývojára a ukáže ju. Nič neukladá.
#[tauri::command(async)]
fn preview_report(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    note: String,
) -> Result<String, String> {
    diary::command("preview_report", &[], || {
        let text = report::compose(&program, &catalog, &Site::new(&program), &note)?;
        *open(&work.report) = Some((note, text.clone()));
        Ok(text)
    })
}

/// Uloží správu pre vývojára a vráti, kde je. S `shown` presne tú, ktorú si človek prezrel.
#[tauri::command(async)]
fn save_report(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    note: String,
    shown: bool,
) -> Result<String, String> {
    diary::command("save_report", &[], || {
        let seen = open(&work.report).take();
        let path = match seen.filter(|(old, _)| shown && *old == note) {
            Some((_, text)) => program.with(&catalog, 0, |_, host| report::save(host, &text))?,
            None => report::create_file(&program, &catalog, &note),
        }?;
        *open(&work.log) = Some(path.clone());
        Ok(path.display().to_string())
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
        Ok(Start::Window(window)) if watch::is_wanted() => return Err(watch::run(window)),
        // Správu bez okna posúdi `report`.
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
    if !unattended::wanted() || report::wanted() {
        zora_helper::windows::show_message(text);
    }
}

#[cfg(not(windows))]
fn show_error(text: &str) {
    eprintln!("ZORA: {text}");
}

fn main() -> ExitCode {
    diary::watch_panics();
    // Hodnota žije do konca programu, dovtedy sa jeho súbor nedá vymeniť.
    #[cfg(windows)]
    let mut window = match prepare() {
        Ok(window) => window,
        Err(code) => return code,
    };
    #[cfg(windows)]
    window.watch_helper(diary::helper);
    // Správu bez okna treba aj vtedy, keď nejde nič iné, preto pri nej Dohľad nie je.
    #[cfg(windows)]
    if !report::wanted() {
        watch::start(&window);
    }
    let lists = (embedded(), program::programs(), zora_core::apps::embedded());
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
    if report::wanted() {
        return report::emergency(&program, &catalog);
    }
    if unattended::wanted() {
        return unattended::run(&program, &catalog);
    }
    let access = program.folder_access();
    let programs = &program.list.programs;
    let mut choice = view::overview(
        &catalog,
        programs,
        &program.apps,
        &access,
        program.account_problem(),
    );
    let site = Site::new(&program);
    let elevated = program.is_elevated();
    let begun = program.with(&catalog, 0, |_, host| {
        let updates = updates::state(host.data.as_deref(), elevated);
        (diary::begin(host, "okno", &site, "Zora"), updates)
    });
    if let Ok((unfinished, updates)) = begun {
        (choice.unfinished, choice.updates) = (unfinished, updates);
    }
    choice.diary = diary::is_on();
    watch::report();
    let result = tauri::Builder::default()
        .manage(choice)
        .manage(catalog)
        .manage(program)
        .manage(Work::default())
        .manage(Forbidden::default())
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
            comparison,
            startup_programs,
            signature,
            open_settings,
            restart,
            note_activity,
            keep_diary,
            clear_diaries,
            preview_report,
            save_report,
            updates::check_version,
            updates::fetch_version,
            updates::skip_version,
            updates::keep_checking,
            updates::show_release
        ])
        .on_window_event(|window, event| {
            #[cfg(all(windows, feature = "skusobny-pad"))]
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                zora_helper::windows::crash_on_purpose("okno");
            }
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Work>().keeps_open()
            {
                api.prevent_close();
            }
        })
        .setup(|app| {
            match open_window(app) {
                Ok(()) => diary::window_lives(),
                Err(error) => {
                    let (program, catalog) = (app.state::<Program>(), app.state::<Catalog>());
                    window_failed(&program, &catalog, &error);
                    std::process::exit(1);
                }
            }
            diary::watch_page();
            Ok(())
        })
        .build(tauri::generate_context!());
    match result {
        Ok(app) => {
            // Program sa skončí v tomto volaní, tesne predtým príde `Exit`.
            app.run(|_, event| {
                if matches!(event, RunEvent::Exit) {
                    diary::end();
                }
            });
            ExitCode::SUCCESS
        }
        Err(error) => {
            diary::window_failed(&error.to_string());
            show_error(&format!("Okno sa nepodarilo otvoriť: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Bez okna si človek správu pre vývojára nevytvorí, preto vznikne hneď.
fn window_failed(program: &Program, catalog: &Catalog, error: &tauri::Error) {
    diary::window_failed(&error.to_string());
    let report = report::create_file(program, catalog, "");
    let mut text = format!("Okno sa nepodarilo otvoriť: {error}");
    for (what, place) in [
        ("Denník", diary::place()),
        ("Správa pre vývojára", report.ok()),
    ] {
        if let Some(place) = place {
            text.push_str(&format!("\n\n{what} je v súbore\n{}", place.display()));
        }
    }
    show_error(&text);
}

/// Otvorí okno. WebView2 má svoje súbory v priečinku ZORY, aby po nej v profile konta ostal jediný.
fn open_window(app: &tauri::App) -> tauri::Result<()> {
    for config in &app.config().app.windows {
        // Napísané texty si WebView2 nemá pamätať: nedopĺňa polia a z behu nič neukladá.
        let window = tauri::WebviewWindowBuilder::from_config(app, config)?
            .general_autofill_enabled(false)
            .incognito(true)
            .on_page_load(|_, page| {
                diary::note(match page.event() {
                    PageLoadEvent::Started => "stránka: načítava sa",
                    PageLoadEvent::Finished => "stránka: načítaná",
                })
            });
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
