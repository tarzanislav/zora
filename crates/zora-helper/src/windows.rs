//! Spojenie so skutočným Windows: spustenie oboch častí, ich vzájomné overenie a priečinky na
//! záznamy.

use std::ffi::OsString;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::ExitCode;
use std::time::Duration;

use zora_core::catalog::{Setting, embedded};
use zora_core::system::SystemError;
use zora_win::ThisComputer;
use zora_win::files::{is_link, open_file, open_folder};
use zora_win::pipe::{self, Pipe};
use zora_win::process::{self, Rights};
use zora_win::security::{KnownFolder, create_folder, describe, known_folder, random_key};

use crate::access::{self, FolderAccess};
use crate::protocol::{Reply, send};
use crate::{Link, Session, Store, serve};

/// Prvý parameter skrytej časti, za ním nasleduje kľúč kanála. Nikomu inému neslúži.
const SWITCH: &str = "--skryta-cast";

/// Najdlhšie čakanie na druhú časť. Program z pomalého USB kľúča kontroluje aj antivírus.
const CONNECT: Duration = Duration::from_secs(60);

const FOLDER: &str = "Zora";

/// Priečinok záznamov počítača: vlastnia ho správcovia, zapisujú iba oni a systém, ostatní čítajú
/// a nič sa nededí z nadradeného priečinka.
const RECORDS: &str = "O:BAG:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;BU)";

const REFUSED: &str = "práva správcu neboli potvrdené, na počítači sa nič nezmenilo";
const ELEVATED: &str = "ZORA beží s právami správcu, takže by voľby konta mohla zapísať inému \
                        kontu, než ktoré je prihlásené. Spusti ju obyčajným dvojklikom.";
const ALWAYS_ELEVATED: &str = "toto konto má práva správcu stále (UAC je vypnuté alebo ide \
                               o vstavaného správcu), preto ZORA voľby konta nemení. Zapni UAC \
                               a spusti ZORU obyčajným dvojklikom.";
const OTHER_ACCOUNT: &str = "ZORA beží pod iným kontom, než ktoré je prihlásené. Spusti ju \
                             obyčajným dvojklikom.";

impl Link for Pipe {
    fn limit(&mut self, time: Duration) {
        self.set_limit(time);
    }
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
    process::harden().map_err(text)?;
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match &args[..] {
        [first, rest @ ..] if first == SWITCH => {
            let done = run_helper(rest);
            // Skrytá časť nemá kam písať. Prečo skončila, povie oknu; cudziemu programu nič.
            Ok(Start::Helper(if done.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }))
        }
        _ => Window::new().map(Start::Window),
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
    let catalog = embedded().map_err(|_| "katalóg je chybný")?;
    let store = || computer_store(true)?.ok_or_else(|| "priečinok zmizol".to_owned());
    serve(&mut pipe, &mut ThisComputer, &catalog, &store).map_err(text)
}

/// Program bez práv správcu. Kým žije, súbor programu sa nedá vymeniť.
#[derive(Debug)]
pub struct Window {
    program: PathBuf,
    locked: Result<File, String>,
    rights: Rights,
}

impl Window {
    fn new() -> Result<Self, String> {
        // Skutočná cesta bez odkazov a písmen sieťových diskov; iné konto správcu ich nevidí.
        let program = std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .map_err(text)?;
        let locked = open_file(&program)
            .map_err(|error| format!("súbor programu sa nedá ochrániť pred výmenou: {error}"));
        Ok(Self {
            program: without_prefix(program),
            locked,
            rights: process::rights().map_err(text)?,
        })
    }

    /// Beh pre túto verziu katalógu.
    pub fn session<'a>(&'a self, catalog: &'a [Setting]) -> Session<'a> {
        Session {
            catalog,
            system: Box::new(ThisComputer),
            account: self.account_store(),
            computer: Box::new(|| computer_store(false)),
            helper: Box::new(|| self.start_helper()),
        }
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
    fn account_store(&self) -> Result<Store, String> {
        match self.rights {
            Rights::Ordinary => {}
            Rights::Elevated => return Err(ELEVATED.to_owned()),
            Rights::AlwaysElevated => return Err(ALWAYS_ELEVATED.to_owned()),
            Rights::OtherAccount => return Err(OTHER_ACCOUNT.to_owned()),
        }
        let folder = known_folder(KnownFolder::LocalAppData).map_err(text)?;
        let open = |path: &Path| open_file(path).map_err(text);
        Ok(Store::new(folder.join(FOLDER), None, open))
    }

    fn start_helper(&self) -> Result<Box<dyn Link>, String> {
        self.locked.as_ref().map_err(Clone::clone)?;
        let key = random_key().map_err(text)?;
        let server = pipe::Server::create(&key).map_err(text)?;
        process::let_administrators_identify().map_err(text)?;
        let helper = match process::launch_elevated(&self.program, &format!("{SWITCH} {key}")) {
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

/// Záznamy počítača. S `create` priečinok podľa potreby vznikne; `None`, keď nie je a vzniknúť
/// nemal. Overuje sa vždy až otvorený priečinok, aj ten práve vytvorený, a ostáva otvorený.
fn computer_store(create: bool) -> Result<Option<Store>, String> {
    let folder = known_folder(KnownFolder::ProgramData)
        .map_err(text)?
        .join(FOLDER);
    let untrusted = |reason: String| {
        format!(
            "priečinku {} nemožno veriť: {reason}. Nechaj ho správcom preveriť a odstrániť, ZORA \
             si potom vytvorí vlastný",
            folder.display()
        )
    };
    // Práva priečinka v sieti hlási server a ten môže tvrdiť čokoľvek.
    let local = matches!(folder.components().next(), Some(Component::Prefix(start))
        if matches!(start.kind(), Prefix::Disk(_)));
    if !local {
        return Err(untrusted("nie je na tomto počítači".to_owned()));
    }
    if create {
        create_folder(&folder, RECORDS)
            .map_err(|error| format!("priečinok {} nevznikol: {error}", folder.display()))?;
    }
    let held = match open_folder(&folder) {
        Err(error) if error.kind() == ErrorKind::NotFound && !create => return Ok(None),
        result => result.map_err(|error| untrusted(text(error)))?,
    };
    trust(&held, true).map_err(untrusted)?;
    Ok(Some(Store::new(folder, Some(held), |path| {
        let file = open_file(path).map_err(text)?;
        trust(&file, false).map(|()| file)
    })))
}

/// Overí otvorený priečinok alebo súbor so záznamami počítača.
fn trust(file: &File, folder: bool) -> Result<(), String> {
    if is_link(file).map_err(text)? {
        return Err("je to odkaz na iné miesto".to_owned());
    }
    if file.metadata().map_err(text)?.is_dir() != folder {
        return Err("nie je to, čo má byť".to_owned());
    }
    access::is_protected(&describe(file).map_err(text)?)
}

fn text(error: impl ToString) -> String {
    error.to_string()
}
