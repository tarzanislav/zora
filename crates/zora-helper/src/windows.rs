//! Spojenie so skutočným Windows: spustenie oboch častí, ich vzájomné overenie a miesta na záznamy.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use zora_core::catalog::{Scope, Setting, embedded};
use zora_core::programs::{self, Added, Day, Entry, Found, Identity, Program, Programs};
use zora_core::record::Record;
use zora_core::startup::with_programs;
use zora_core::system::SystemError;
use zora_win::download::{Redirect, download};
use zora_win::files::{free_space, lock_file, open_folder};
use zora_win::package::SignedPackage;
use zora_win::pipe::{self, Pipe};
use zora_win::process::{self, Process};
pub use zora_win::process::{Rights, show_message};
use zora_win::records::{ComputerRecords, ProgramRecords};
use zora_win::screen::has_screen;
use zora_win::security::{describe, local_app_data, random_key};
use zora_win::startup;
use zora_win::vault::{self, Turn, program_files, program_files_32};
use zora_win::version::processor;
use zora_win::{ThisComputer, hash, installed, launch};

use crate::access::{self, FolderAccess};
use crate::programs::{Ended, Inventory, Launch, Vault, Workshop};
use crate::protocol::{Reply, send};
use crate::supply::Source;
use crate::{Folder, Helper, Link, Records, Session, Wire, run_number, serve};

/// Prvý parameter skrytej časti, za ním nasleduje kľúč kanála. Nikomu inému neslúži.
const SWITCH: &str = "--skryta-cast";

/// Najdlhšie čakanie na druhú časť. Program z pomalého USB kľúča kontroluje aj antivírus.
const CONNECT: Duration = Duration::from_secs(60);

/// Ako dlho čaká okienko so zoznamom programov na odpoveď. Je to menej, než koľko okno čaká na ďalšiu
/// správu.
const ANSWER: Duration = Duration::from_secs(4 * 60);

/// Koľko času dostane, čo po inštalátore ostalo bežať.
const REST: Duration = Duration::from_secs(30);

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

/// Zoznam nainštalovaných programov a záznamy ZORY na tomto počítači.
#[derive(Debug)]
pub struct Installed {
    /// Či pozerať aj na programy iba pre konto, pod ktorým ZORA beží.
    account: bool,
}

impl Installed {
    /// Ako ho vidí okno: aj s programami prihláseného konta.
    pub const WINDOW: Self = Self { account: true };
}

impl Inventory for Installed {
    fn find(&self, identity: &Identity) -> Result<Option<Found>, String> {
        installed::find(identity, self.account).map_err(unlisted)
    }

    fn entry(&self, entry: &Entry) -> Result<Option<Found>, String> {
        installed::entry(entry).map_err(unlisted)
    }

    fn added(&self) -> Result<Vec<(String, Added)>, String> {
        let all = ProgramRecords::default().all().map_err(unusable)?;
        let read = |(id, text): (String, String)| Ok((id, Added::from_json(&text)?));
        all.into_iter().map(read).collect()
    }

    fn roots(&self) -> Result<Vec<String>, String> {
        let roots = [program_files(), program_files_32()];
        let text = |root: Result<PathBuf, SystemError>| {
            root.map(|root| root.display().to_string()).map_err(text)
        };
        roots.into_iter().map(text).collect()
    }

    fn overridden(&self) -> Result<Vec<String>, String> {
        launch::overridden_variables().map_err(|error| format!("premenné konta: {error}"))
    }

    fn is_in_account(&self, identity: &Identity) -> Result<bool, String> {
        installed::is_in_account(identity)
            .map_err(|error| format!("zápisy Windows Installera: {error}"))
    }

    fn is_used(&self, folder: &str) -> Result<bool, String> {
        match fs::read_dir(program_files().map_err(text)?.join(folder)) {
            Ok(mut inside) => Ok(inside.next().is_some()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(format!("priečinok {folder} v Program Files: {error}")),
        }
    }
}

fn unlisted(error: SystemError) -> String {
    format!("zoznam nainštalovaných programov sa nedá prečítať: {error}")
}

/// Inštalovanie na tomto počítači; iba v skrytej časti.
struct ThisWorkshop {
    installed: Installed,
    turn: Option<Turn>,
}

impl Inventory for ThisWorkshop {
    fn find(&self, identity: &Identity) -> Result<Option<Found>, String> {
        self.installed.find(identity)
    }

    fn entry(&self, entry: &Entry) -> Result<Option<Found>, String> {
        self.installed.entry(entry)
    }

    fn added(&self) -> Result<Vec<(String, Added)>, String> {
        self.installed.added()
    }

    fn roots(&self) -> Result<Vec<String>, String> {
        self.installed.roots()
    }

    fn overridden(&self) -> Result<Vec<String>, String> {
        self.installed.overridden()
    }

    fn is_in_account(&self, identity: &Identity) -> Result<bool, String> {
        self.installed.is_in_account(identity)
    }

    fn is_used(&self, folder: &str) -> Result<bool, String> {
        self.installed.is_used(folder)
    }
}

impl Workshop for ThisWorkshop {
    fn today(&self) -> Day {
        Day::today()
    }

    fn confirm(&mut self, question: &str) -> Result<bool, String> {
        process::ask(question, ANSWER)
            .map_err(|error| format!("Windows neukázal okienko na potvrdenie: {error}"))
    }

    fn open(&mut self) -> Result<(), String> {
        launch::keep_awake();
        self.turn = Some(Turn::take().map_err(text)?);
        Ok(())
    }

    fn newest_list(&self) -> Result<u32, String> {
        ComputerRecords::default().newest_list().map_err(unusable)
    }

    fn remember_list(&mut self, number: u32) -> Result<(), String> {
        let records = ComputerRecords::default();
        records.remember_list(number).map_err(unusable)
    }

    fn note(&mut self, id: &str, added: Option<&Added>) -> Result<(), String> {
        let record = added.map(Added::to_json).transpose()?;
        let records = ProgramRecords::default();
        records.write(id, record.as_deref()).map_err(unusable)
    }

    fn vault(&mut self) -> Result<Box<dyn Vault>, String> {
        let vault = vault::Vault::create();
        let vault = vault.map_err(|error| format!("chránený priečinok nevznikol: {error}"))?;
        Ok(Box::new(vault))
    }
}

impl Vault for vault::Vault {
    fn create(&mut self, name: &str) -> Result<(), String> {
        self.create_file(name).map_err(text)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.write(bytes).map_err(text)
    }

    fn seal(&mut self) -> Result<String, String> {
        self.seal().map_err(text)
    }

    fn run(&mut self, launch: &Launch<'_>, limit: Duration) -> Result<Ended, String> {
        let path = |path: Result<PathBuf, SystemError>| {
            path.map(|path| path.display().to_string()).map_err(text)
        };
        let file = self.file().map(|file| file.display().to_string());
        let (program, line) = launch.command(
            &file.unwrap_or_default(),
            &path(program_files())?,
            &path(process::system_folder())?,
        );
        let rest = matches!(launch, Launch::Install(_)).then_some(REST);
        let code = launch::run(Path::new(&program), &line, self.folder(), limit, rest);
        let code = code.map_err(|error| format!("spustiť sa ho nepodarilo: {error}"))?;
        if code.is_none() {
            self.keep();
        }
        Ok(code.map_or(Ended::Running, Ended::Code))
    }
}

/// Sťahovanie a súbory pre okno.
#[derive(Debug)]
pub struct Internet;

impl Source for Internet {
    fn download(
        &self,
        program: &Program,
        file: &mut File,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), String> {
        let (host, path) = program.address().ok_or("adresa nie je https")?;
        // Bez pevného odtlačku má súbor prísť priamo od vydavateľa.
        let redirect = if program.latest.is_some() {
            Redirect::Never
        } else {
            Redirect::Https
        };
        download(host, path, program.sizes(), redirect, file, progress)
    }

    fn hold(&self, path: &Path) -> std::io::Result<File> {
        lock_file(path)
    }

    fn sha256(&self, file: &mut File) -> std::io::Result<String> {
        hash::sha256(file)
    }

    fn verify(&self, program: &Program, file: &File, path: &Path) -> Result<Program, String> {
        let package = SignedPackage::new(file, path);
        if package.is_revoked() {
            return Err("súbor je podpísaný certifikátom, ktorý vydavateľ odvolal".to_owned());
        }
        program.verify(&package)
    }

    fn free_space(&self, folder: &Path) -> Option<u64> {
        free_space(folder)
    }
}

/// Zabudovaný zoznam programov pre procesor tohto počítača.
pub fn programs() -> Result<Programs, String> {
    let list = programs::embedded().map_err(|_| "zoznam programov je chybný")?;
    Ok(list.on(processor().map_err(text)?))
}

/// Spadne, keď sa program volá `pad-<place>.exe`. Iba v skúšobnom zostavení.
#[cfg(feature = "skusobny-pad")]
#[allow(clippy::panic)]
pub fn crash_on_purpose(place: &str) {
    let program = std::env::current_exe().unwrap_or_default();
    if program
        .file_stem()
        .is_some_and(|name| *name == *format!("pad-{place}"))
    {
        panic!("naschvál, {place}");
    }
}

/// Celá práca skrytej časti na tomto počítači.
fn serve_computer(link: &mut dyn Link) -> Result<(), String> {
    #[cfg(feature = "skusobny-pad")]
    crash_on_purpose("skryta-cast");
    let settings = own_settings()?;
    let programs = programs()?;
    let helper = Helper {
        system: &mut ThisComputer,
        catalog: &settings,
        records: &ComputerRecords::default(),
        programs: &programs,
        workshop: &mut ThisWorkshop {
            installed: Installed { account: false },
            turn: None,
        },
    };
    serve(link, helper).map_err(text)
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
    let is_helper = args.first().is_some_and(|first| first == SWITCH);
    let program = prepare(is_helper);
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

/// Ochrany pri štarte. Vráti cestu, ktorou bol program spustený.
fn prepare(is_helper: bool) -> Result<PathBuf, String> {
    process::harden().map_err(text)?;
    if is_helper {
        launch::replace_environment().map_err(text)?;
    }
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
    serve_computer(&mut pipe)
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
    note: Note,
}

/// Komu povedať, čo robí skrytá časť. Text je celý z programu, nič z počítača v ňom nie je.
pub type Note = fn(&str);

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
            note: |_| {},
        })
    }

    /// Odteraz sa bude hlásiť začiatok a koniec skrytej časti. Hlási ich aj iné vlákno.
    pub fn watch_helper(&mut self, note: Note) {
        self.note = note;
    }

    /// S akými právami program beží.
    pub fn rights(&self) -> Rights {
        self.rights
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

    /// Či smie bežať Dohľad: iba bez práv správcu a pod kontom, ktoré je pri tejto obrazovke prihlásené.
    /// Inak by zapisoval do priečinkov, ktoré patria niekomu inému.
    pub fn may_watch(&self) -> Result<(), String> {
        if self.is_elevated() {
            Err("ZORA beží s právami správcu".to_owned())
        } else if self.rights != Rights::Ordinary || !process::is_on_own_desktop() {
            Err("ZORA nebeží pod kontom, ktoré je prihlásené pri obrazovke".to_owned())
        } else {
            Ok(())
        }
    }

    /// Súbor programu, skutočná cesta bez odkazov.
    pub fn program(&self) -> &Path {
        &self.program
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
        let asked = Instant::now();
        (self.note)("Windows sa pýta na povolenie");
        let helper =
            match process::launch_elevated(&self.program, &format!("{SWITCH} {key}"), owner) {
                Ok(Some(helper)) => helper,
                Ok(None) => {
                    (self.note)("povolenie nikto nepotvrdil");
                    return Err(REFUSED.to_owned());
                }
                Err(SystemError::Denied) => {
                    return Err("správca počítača nedovoľuje práva správcu potvrdiť".to_owned());
                }
                Err(error) => return Err(format!("práva správcu sa nepodarilo získať: {error}")),
            };
        let waited = asked.elapsed().as_millis();
        (self.note)(&format!("spustená, na povolenie sa čakalo {waited} ms"));
        let pipe = server.accept(&helper, CONNECT).map_err(text);
        report_end(helper, self.note);
        Ok(Box::new(pipe?))
    }
}

/// Povie, ako skrytá časť skončila. Čaká na to vlastné vlákno, práca sa tým nezdrží.
fn report_end(helper: Process, note: Note) {
    std::thread::spawn(move || match helper.wait() {
        Ok(code) => note(&format!("skončila, kód {code}")),
        Err(error) => note(&format!("jej koniec sa nedá zistiť: {error}")),
    });
}

/// Skrytá časť v inom vlákne tohto programu, ktorý práva správcu už má. Pravidlá aj záznamy má tie
/// isté ako samostatná.
fn serve_here() -> Result<Box<dyn Link>, String> {
    if !process::is_administrator().map_err(text)? {
        return Err("Windows nepridelil práva správcu".to_owned());
    }
    let (window, mut link) = Wire::pair().map_err(text)?;
    std::thread::spawn(move || serve_computer(&mut link));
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
