//! Spojenie so skutočným Windows: spustenie oboch častí, ich vzájomné overenie a miesta na záznamy.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use zora_core::catalog::{Scope, Setting, embedded};
use zora_core::record::Record;
use zora_core::startup::with_programs;
use zora_core::system::SystemError;
use zora_win::ThisComputer;
use zora_win::files::{lock_file, open_folder};
use zora_win::pipe::{self, Pipe};
pub use zora_win::process::show_message;
use zora_win::process::{self, Rights};
use zora_win::records::ComputerRecords;
use zora_win::screen::has_screen;
use zora_win::security::{describe, local_app_data, random_key};
use zora_win::startup;

use crate::access::{self, FolderAccess};
use crate::protocol::{Reply, send};
use crate::{Folder, Link, Records, Session, Wire, run_number, serve};

/// Prvý parameter skrytej časti, za ním nasleduje kľúč kanála. Nikomu inému neslúži.
const SWITCH: &str = "--skryta-cast";

/// Najdlhšie čakanie na druhú časť. Program z pomalého USB kľúča kontroluje aj antivírus.
const CONNECT: Duration = Duration::from_secs(60);

const REFUSED: &str = "práva správcu neboli potvrdené, na počítači sa nič nezmenilo";
const ELEVATED: &str = "ZORA beží s právami správcu, takže by voľby konta mohla zapísať inému \
                        kontu, než ktoré je prihlásené. Spusti ju obyčajným dvojklikom.";
const ALWAYS_ELEVATED: &str = "toto konto má práva správcu stále (UAC je vypnuté alebo ide \
                               o vstavaného správcu), preto ZORA voľby konta nemení. Zapni UAC \
                               a spusti ZORU obyčajným dvojklikom.";
const OTHER_ACCOUNT: &str = "ZORA beží pod iným kontom, než ktoré je prihlásené. Spusti ju \
                             obyčajným dvojklikom.";
const UNATTENDED_ELEVATED: &str = "ZORA beží s právami správcu, preto mení iba počítač. Voľby \
                                   konta nastaví pod prihláseným kontom bez týchto práv; \
                                   vstavanému správcovi a pri vypnutom UAC ich nemení";
const NOBODY: &str = "o práva správcu nemá kto požiadať, pri tomto spustení nikto nie je pri \
                      obrazovke";
const NO_WINDOW: &str = "ZORA sa nespúšťa ako správca. Spusti ju obyčajným dvojklikom; o práva \
                         správcu si povie sama, keď ich bude treba.";
const OTHER_DESKTOP: &str = "ZORA otvorí okno iba kontu, ktoré je prihlásené pri tejto obrazovke. \
                             Spusti ju pod ním, obyčajným dvojklikom.";

impl Link for Pipe {
    fn limit(&mut self, time: Duration) {
        self.set_limit(time);
    }
}

impl Records for ComputerRecords {
    fn numbers(&self) -> Result<Vec<u64>, String> {
        let names = self.names().map_err(unusable)?;
        Ok(names.iter().filter_map(|name| run_number(name)).collect())
    }

    fn claim(&self, number: u64) -> Result<bool, String> {
        self.claim(number).map_err(unusable)
    }

    fn load(&self, number: u64) -> Result<Record, String> {
        match self.read(number).map_err(unusable)? {
            Some(text) => Record::from_json(&text).map_err(unusable),
            None => Ok(Record::default()),
        }
    }

    fn save(&self, number: u64, record: &Record) -> Result<(), String> {
        self.write(number, &record.to_json()?).map_err(unusable)
    }

    fn remove(&self, number: u64) -> Result<(), String> {
        self.remove(number).map_err(unusable)
    }
}

fn unusable(reason: impl ToString) -> String {
    format!("záznamy počítača v registri: {}", reason.to_string())
}

/// Ktorá časť programu sa práve spustila.
#[derive(Debug)]
pub enum Start {
    /// Skrytá časť, a tá už skončila. Program má skončiť s týmto kódom.
    Helper(ExitCode),
    /// Okno alebo textový režim.
    Window(Window),
}

/// Volá sa ako úplne prvé v `main`, skôr než sa načíta okno.
pub fn start() -> Result<Start, String> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let program = prepare();
    match &args[..] {
        [first, rest @ ..] if first == SWITCH => {
            let done = program.and_then(|_| run_helper(rest));
            // Skrytá časť nemá kam písať. Prečo skončila, povie oknu; cudziemu programu nič.
            Ok(Start::Helper(if done.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }))
        }
        _ => program.and_then(Window::new).map(Start::Window),
    }
}

/// Ochrany spoločné pre obe časti. Vráti cestu, ktorou bol program spustený.
fn prepare() -> Result<PathBuf, String> {
    process::harden().map_err(text)?;
    let program = std::env::current_exe().map_err(text)?;
    refuse_redirection(&program)?;
    Ok(program)
}

/// Priečinok „<program>.local“ má podľa návrhu Windows prednosť pred zostavami WinSxS. Skúšky na
/// zostavách 26100 a 26200 ním knižnicu podvrhnúť nevedeli, staršie Windows 11 však overené nie sú
/// a takýto priečinok tam nikdy nemá čo robiť.
fn refuse_redirection(program: &Path) -> Result<(), String> {
    let mut local = program.as_os_str().to_owned();
    local.push(".local");
    match fs::symlink_metadata(&local) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err(format!(
            "Vedľa programu je „{}“, odkiaľ by Windows mohol načítať cudzie knižnice. Zmaž ho \
             alebo skopíruj samotný program do iného priečinka.",
            Path::new(&local).display()
        )),
    }
}

fn run_helper(args: &[OsString]) -> Result<(), String> {
    let [key] = args else {
        return Err("chýba kľúč kanála".to_owned());
    };
    let key = key.to_str().ok_or("kľúč kanála je neplatný")?;
    let mut pipe = pipe::connect(key, CONNECT).map_err(text)?;
    if !process::is_administrator().map_err(text)? {
        let reason = "Windows nepridelil práva správcu".to_owned();
        return send(&mut pipe, CONNECT, &Reply::Refused(reason)).map_err(text);
    }
    let settings = own_settings()?;
    let records = ComputerRecords::default();
    serve(&mut pipe, &mut ThisComputer, &settings, &records).map_err(text)
}

/// Z čoho si skrytá časť vyberá: zabudovaný katalóg a programy po štarte, ktoré v počítači sama našla
/// a sama posúdila. Okno jej o nich nepovie nič okrem označenia.
fn own_settings() -> Result<Vec<Setting>, String> {
    let catalog = embedded().map_err(|_| "katalóg je chybný")?;
    let found = startup::list(&[Scope::Computer], false);
    Ok(with_programs(&catalog.settings, &found.programs))
}

/// Program bez práv správcu. Kým žije, súbor programu sa nedá vymeniť.
#[derive(Debug)]
pub struct Window {
    program: PathBuf,
    locked: Result<File, String>,
    rights: Rights,
}

impl Window {
    fn new(program: PathBuf) -> Result<Self, String> {
        // Skutočná cesta bez odkazov a písmen sieťových diskov; iné konto správcu ich nevidí.
        let program = program.canonicalize().map_err(text)?;
        let locked = lock_file(&program)
            .map_err(|error| format!("súbor programu sa nedá ochrániť pred výmenou: {error}"));
        Ok(Self {
            program: without_prefix(program),
            locked,
            rights: process::rights().map_err(text)?,
        })
    }

    /// Či sa smie otvoriť okno s WebView2. Po voľbe „Spustiť ako správca“ nie: premennou prostredia
    /// alebo politikou vie konto WebView2 určiť, odkiaľ načíta prehliadač, a ten by dostal práva,
    /// ktoré konto samo nemá.
    ///
    /// Na ploche iného konta sa okno neotvorí nikdy: jeho programy by ho mohli ovládať. Kontu, ktoré
    /// má práva správcu stále, sa na vlastnej ploche otvorí. Kto ho ovláda, tie práva už má.
    pub fn may_show(&self) -> Result<(), String> {
        if self.rights == Rights::Elevated {
            Err(NO_WINDOW.to_owned())
        } else if !process::is_on_own_desktop() {
            Err(OTHER_DESKTOP.to_owned())
        } else {
            Ok(())
        }
    }

    /// Beh pre túto verziu katalógu. `owner` je značka okna, ktorému patrí otázka UAC, alebo nula.
    pub fn session<'a>(&'a self, catalog: &'a [Setting], owner: isize) -> Session<'a> {
        Session {
            catalog,
            system: Box::new(ThisComputer),
            account: self.account_records(),
            computer: Box::new(ComputerRecords::default()),
            helper: Box::new(move || self.start_helper(owner)),
        }
    }

    /// Či program beží s právami správcu, teda aj pod kontom SYSTEM.
    pub fn is_elevated(&self) -> bool {
        matches!(self.rights, Rights::Elevated | Rights::AlwaysElevated)
    }

    /// Beh bez okna a bez otázok ZORY. S právami správcu mení počítač priamo a konto nikdy, bez nich
    /// sa raz opýta Windows, ak sa má koho.
    pub fn unattended<'a>(&'a self, catalog: &'a [Setting]) -> Session<'a> {
        let mut session = self.session(catalog, 0);
        if self.is_elevated() {
            session.account = Err(UNATTENDED_ELEVATED.to_owned());
            session.helper = Box::new(serve_here);
        } else if !has_screen() {
            session.helper = Box::new(|| Err(NOBODY.to_owned()));
        }
        session
    }

    /// Kam s právami správcu patrí krátky výsledok behu bez otázok: k záznamom počítača, kam bežné
    /// konto nezapíše. Do profilu konta ani vedľa programu sa vtedy nezapisuje nič.
    pub fn save_last_run(&self, result: &str) -> Result<(), String> {
        ComputerRecords::default()
            .write_last_run(result)
            .map_err(unusable)
    }

    /// Kto môže vymeniť program alebo k nemu niečo pridať.
    pub fn folder_access(&self) -> FolderAccess {
        let judge = || {
            if self.program.to_string_lossy().starts_with(r"\\") {
                return Err("priečinok je v sieti a jeho práva určuje server".to_owned());
            }
            let folder = self.program.parent().ok_or("priečinok sa nenašiel")?;
            let folder = open_folder(folder).map_err(text)?;
            let account = process::account_sid().map_err(text)?;
            Ok(access::of_folder(
                &describe(&folder).map_err(text)?,
                &account,
            ))
        };
        judge().unwrap_or_else(FolderAccess::Unknown)
    }

    /// So zvýšenými právami sa do priečinka ani registra konta nesmie zapisovať: konto si tam môže
    /// nastražiť odkaz a zápis by skončil na mieste, kam samo nesmie.
    fn account_records(&self) -> Result<Folder, String> {
        match self.account_problem() {
            None => Ok(Folder::new(data_folder()?)),
            Some(problem) => Err(problem.to_owned()),
        }
    }

    /// Prečo ZORA voľby konta nezmení; `None`, keď ich zmení.
    pub fn account_problem(&self) -> Option<&'static str> {
        match self.rights {
            Rights::Ordinary => None,
            Rights::Elevated => Some(ELEVATED),
            Rights::AlwaysElevated => Some(ALWAYS_ELEVATED),
            Rights::OtherAccount => Some(OTHER_ACCOUNT),
        }
    }

    /// Priečinok, z ktorého bol program spustený.
    pub fn program_folder(&self) -> Option<&Path> {
        self.program.parent()
    }

    fn start_helper(&self, owner: isize) -> Result<Box<dyn Link>, String> {
        self.locked.as_ref().map_err(Clone::clone)?;
        let key = random_key().map_err(text)?;
        let server = pipe::Server::create(&key).map_err(text)?;
        let helper =
            match process::launch_elevated(&self.program, &format!("{SWITCH} {key}"), owner) {
                Ok(Some(helper)) => helper,
                Ok(None) => return Err(REFUSED.to_owned()),
                Err(SystemError::Denied) => {
                    return Err("správca počítača nedovoľuje práva správcu potvrdiť".to_owned());
                }
                Err(error) => return Err(format!("práva správcu sa nepodarilo získať: {error}")),
            };
        let pipe = server.accept(&helper, CONNECT).map_err(text)?;
        Ok(Box::new(pipe))
    }
}

/// Skrytá časť v inom vlákne tohto programu, ktorý práva správcu už má. Pravidlá aj záznamy má tie
/// isté ako samostatná.
fn serve_here() -> Result<Box<dyn Link>, String> {
    if !process::is_administrator().map_err(text)? {
        return Err("Windows nepridelil práva správcu".to_owned());
    }
    let settings = own_settings()?;
    let (window, mut link) = Wire::pair().map_err(text)?;
    std::thread::spawn(move || {
        let records = ComputerRecords::default();
        serve(&mut link, &mut ThisComputer, &settings, &records)
    });
    Ok(Box::new(window))
}

/// Jediný priečinok ZORY v profile konta.
pub fn data_folder() -> Result<PathBuf, String> {
    Ok(local_app_data().map_err(text)?.join("Zora"))
}

/// Cesta bez predpony `\\?\`, ktorej spúšťanie programov nerozumie.
fn without_prefix(path: PathBuf) -> PathBuf {
    match path.to_str() {
        Some(text) => match text.strip_prefix(r"\\?\UNC\") {
            Some(rest) => format!(r"\\{rest}").into(),
            None => text.strip_prefix(r"\\?\").unwrap_or(text).into(),
        },
        None => path,
    }
}

fn text(error: impl ToString) -> String {
    error.to_string()
}
