//! Dohľad v tom istom programe: kto a kedy ho spustí, kedy odmietne a čo o ňom vie okno. Čo sleduje a čo
//! smie zapísať, je v `zora-watch`.
//!
//! Vývojová zostava ho spúšťa vždy, vydaná nikdy; rozhodla o tom zostava, nie prepínač. Je to samostatný
//! proces bez okna, spustí sa ešte pred načítaním okna a skončí, keď nežije žiadny proces ZORY. So
//! skrytou časťou ani s oknom sa nerozpráva: od okna dostane iba jeho číslo a overí si ho.

/// Prvý parameter Dohľadu, za ním nasleduje číslo ZORY, ktorá ho spustila.
#[cfg(windows)]
const SWITCH: &str = "--dohlad";

/// Či ho táto zostava má.
#[cfg(windows)]
fn exists() -> bool {
    !zora_core::stamp::is_release()
}

#[cfg(windows)]
pub use here::{is_running, is_wanted, report, run, start};

#[cfg(windows)]
mod here {
    use std::ffi::OsString;
    use std::panic::{self, AssertUnwindSafe, catch_unwind};
    use std::path::Path;
    use std::process::ExitCode;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{JoinHandle, sleep, spawn};
    use std::time::{Duration, Instant};

    use zora_core::catalog::{Catalog, Scope, embedded};
    use zora_core::startup::with_programs;
    use zora_helper::windows::Window;
    use zora_watch::files::{Slow, create_with, dated, forget_old, keep_own};
    use zora_watch::output::{KEEP, Output, PREFIX};
    use zora_watch::text::Cleaner;
    use zora_watch::windows::ThisWorld;
    use zora_watch::{Subject, Watch};
    use zora_win::process::{Process, launch_quietly, parent};
    use zora_win::watch::{Open, Place, account_folders};

    use super::{SWITCH, exists};
    use crate::program::{Program, local_time, programs};
    use crate::run::{Host, hidden};
    use crate::{diary, open};

    /// Kolo sledovania.
    const ROUND: Duration = Duration::from_secs(1);
    /// Ako dlho sa čaká, kým sa skončí Dohľad predošlej ZORY. Ak neskončí, sleduje aj túto.
    const PATIENCE: Duration = Duration::from_secs(20);
    /// Dohľad sa nezačal: nemá naň právo alebo ho nespustila ZORA.
    const REFUSED: u8 = 1;
    /// V tejto relácii už jeden beží.
    const ANOTHER: u8 = 2;

    type Launch = JoinHandle<Result<Process, String>>;

    static LAUNCH: Mutex<Option<Launch>> = Mutex::new(None);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    /// Kde a prečo Dohľad spadol.
    static CRASH: Mutex<String> = Mutex::new(String::new());

    /// Spustí ho z tohto súboru, s rovnakými právami. Štart okna naň nečaká, výsledok povie [`report`].
    pub fn start(window: &Window) {
        if !exists() {
            return;
        }
        let allowed = window.may_watch();
        let program = window.program().to_owned();
        *open(&LAUNCH) = Some(spawn(move || {
            allowed?;
            let parameters = format!("{SWITCH} {}", std::process::id());
            launch_quietly(&program, &parameters).map_err(|error| error.to_string())
        }));
    }

    /// Povie denníku, či Dohľad beží, a neskôr aj to, keby skončil skôr než ZORA.
    pub fn report() {
        let Some(launch) = open(&LAUNCH).take() else {
            return;
        };
        let launched = launch.join();
        let launched = launched.unwrap_or_else(|_| Err("spustenie sa prerušilo".to_owned()));
        match launched {
            Ok(process) => {
                RUNNING.store(true, Ordering::Relaxed);
                diary::note("Dohľad: spustený, píše do súboru dohlad-… v tom istom priečinku");
                spawn(move || {
                    let code = process.wait();
                    RUNNING.store(false, Ordering::Relaxed);
                    diary::note(&match code.map(u8::try_from) {
                        Ok(Ok(ANOTHER)) => {
                            "Dohľad: túto ZORU sleduje ten, ktorý spustila iná".to_owned()
                        }
                        Ok(Ok(code)) => format!("Dohľad: skončil skôr než ZORA, kód {code}"),
                        _ => "Dohľad: skončil skôr než ZORA a nečakane".to_owned(),
                    });
                });
            }
            Err(reason) => diary::foreign("Dohľad: nespustil sa, ", &reason),
        }
    }

    /// Či ho okno má oznámiť.
    pub fn is_running() -> bool {
        RUNNING.load(Ordering::Relaxed)
    }

    /// Či je tento proces Dohľad. Vydaná zostava prepínač nepozná.
    pub fn is_wanted() -> bool {
        exists() && std::env::args_os().nth(1).is_some_and(|arg| arg == SWITCH)
    }

    /// Celý Dohľad. Bez práva na to alebo mimo ZORY hneď skončí a nezapíše nič.
    pub fn run(window: Window) -> ExitCode {
        let args: Vec<OsString> = std::env::args_os().skip(2).collect();
        let Some((root, held)) = window.may_watch().ok().and_then(|()| caller(&args)) else {
            return ExitCode::from(REFUSED);
        };
        let start = Instant::now();
        // Keď ZORA medzitým skončila, niet čo sledovať.
        while start.elapsed() < PATIENCE && held.code().is_none() {
            match Place::take(ROUND) {
                Ok(Some(_place)) => return watch(window, root),
                Ok(None) => {}
                Err(_) => break,
            }
        }
        ExitCode::from(ANOTHER)
    }

    /// ZORA, ktorá Dohľad spustila: číslo z parametra musí patriť rodičovi, a ten musí bežať z toho istého
    /// súboru a byť starší. Kým hodnota žije, číslo nedostane iný proces.
    fn caller(args: &[OsString]) -> Option<(u32, Open)> {
        let [root] = args else {
            return None;
        };
        let root = root.to_str()?.parse().ok()?;
        let caller = (parent().ok()? == root).then(|| Open::new(root))?.ok()?;
        let own = Open::new(std::process::id()).ok()?;
        let same = caller.file()? == own.file()?;
        let older = caller.usage()?.started <= own.usage()?.started;
        (same && older).then_some((root, caller))
    }

    fn watch(window: Window, root: u32) -> ExitCode {
        let lists = (embedded(), programs(), zora_core::apps::embedded());
        let (Ok(catalog), Ok(list), Ok(apps)) = lists else {
            return ExitCode::FAILURE;
        };
        let program = Program { window, list, apps };
        let found = zora_win::startup::list(&[Scope::Account, Scope::Computer], false);
        let catalog = Catalog {
            settings: with_programs(&catalog.settings, &found.programs),
            ..catalog
        };
        panic::set_hook(Box::new(|info| *open(&CRASH) = diary::described(info)));
        let done = program.with(&catalog, 0, |_, host| observe(host, &catalog, root));
        match done {
            Ok(true) => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        }
    }

    /// Sleduje, kým žije ZORA. Vráti, či to skončilo bez vlastného pádu.
    fn observe(host: &Host<'_>, catalog: &Catalog, root: u32) -> bool {
        let Some(data) = host.data.clone() else {
            return false;
        };
        let mut names = hidden(host, std::iter::empty());
        for name in account_folders() {
            names.add(name, "<konto>");
        }
        let text = Cleaner::new(names);
        let own = std::process::id();
        let mut world = ThisWorld::new(
            host.words,
            host.cleanup.apps,
            host.cleanup.packages,
            text.clone(),
            data.clone(),
            own,
        );
        let mut head = vec![diary::title(
            "Dohľad",
            "čo sa v počítači deje, kým beží ZORA",
        )];
        // Ostatné údaje o počítači sa tu nezisťujú, sú v zázname ZORY.
        let windows = zora_win::computer::windows().rows().into_iter();
        let windows = windows.filter(|(name, _)| *name == "Windows");
        head.extend(windows.map(|(name, value)| format!("{name}: {value}")));
        let origin = host.beside.as_deref().map(zora_win::diagnostics::origin);
        head.push(format!(
            "Program beží z: {}",
            origin.unwrap_or("neznáme miesto")
        ));
        let subject = Subject {
            own,
            root,
            data: data.clone(),
            catalog: &catalog.settings,
            head,
        };
        let out = files(host, &data);
        let fell = || {
            let mut text = open(&CRASH).clone();
            if text.is_empty() {
                text.push_str("bez textu");
            }
            text
        };
        let mut watch = Watch::new(&mut world, out, text, subject);
        let whole = catch_unwind(AssertUnwindSafe(|| {
            watch.begin();
            while watch.tick() {
                sleep(ROUND);
            }
            watch.finish("žiadny proces ZORY už nebeží");
        }));
        if whole.is_err() {
            // Bez posledného riadka: podľa neho sa pozná, že súbor nie je celý.
            watch.trouble("Dohľad spadol a ďalej už nesleduje", &fell());
            return false;
        }
        watch.close();
        true
    }

    /// Súbor v profile konta a kópia vedľa programu, s rovnakými pravidlami ako denník.
    fn files(host: &Host<'_>, data: &Path) -> Output {
        let name = dated(PREFIX, &host.computer, local_time(None).unwrap_or(host.now));
        let new = |parent: &Path, name: &str, computer: &str| {
            let mut options = std::fs::File::options();
            let file = create_with(parent, name, keep_own(options.write(true)));
            forget_old(parent, PREFIX, computer, KEEP);
            file.ok().map(|(file, _)| file)
        };
        let _ = std::fs::create_dir_all(data);
        let main = new(data, &name, &host.computer);
        let copy = host.beside.clone().map(|beside| {
            let computer = host.computer.clone();
            Slow::start(move || new(&beside, &name, &computer))
        });
        Output::new(main, copy)
    }
}

#[cfg(not(windows))]
pub fn report() {}

#[cfg(not(windows))]
pub fn is_running() -> bool {
    false
}
