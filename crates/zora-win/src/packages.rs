//! Balíky aplikácií prihláseného konta: čo má, odobratie a vrátenie.
//!
//! Číta sa bežnými funkciami Windows. Na odobratie a vrátenie má Windows iba rozhranie Windows Runtime,
//! preto je tu jediný raz knižnica `windows`; ostatok ZORY ju nepotrebuje. Práva správcu netreba
//! a iných kont sa nič z toho netýka.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Management::Deployment::{DeploymentOptions, PackageManager};
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows_sys::Win32::Storage::Packaging::Appx::{
    FindPackagesByPackageFamily, GetPackageFamilyName, PACKAGE_FILTER_HEAD,
};
use windows_sys::Win32::System::Registry::KEY_ENUMERATE_SUB_KEYS;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use zora_core::apps::Packages;
use zora_core::catalog::Hive;
use zora_core::system::SystemError;

use crate::error::{error, wide};
use crate::process::{account_sid, processes};
use crate::registry::Key;

/// Kde má Windows zoznam balíkov všetkých kont. Microsoft ho neopisuje, preto sa iba číta a to, čo
/// sľubuje, sa po odobratí aj po vrátení overí.
const STORE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore";
/// Balíky pripravené pre nové kontá.
const PREPARED: &str = "Applications";
/// Začiatky SID skutočných ľudí: miestne a doménové kontá a kontá organizácie.
const PEOPLE: [&str; 2] = ["S-1-5-21-", "S-1-12-1-"];

/// Najdlhšie čakanie na jeden balík. Bežne to trvá niekoľko sekúnd.
const LIMIT: Duration = Duration::from_secs(5 * 60);
const STEP: Duration = Duration::from_millis(100);

/// Pomocné procesy Windows s balíkom aplikácie. Nemajú okno a bežia ešte chvíľu po jej zatvorení.
const HELPERS: [&str; 2] = ["RuntimeBroker.exe", "backgroundTaskHost.exe"];

/// Najdlhšie rodinné meno aj s ukončovacou nulou.
const MAX_FAMILY: usize = 65;

/// Balíky konta, pod ktorým program beží.
#[derive(Debug)]
pub struct AccountPackages;

impl Packages for AccountPackages {
    fn find(&self, family: &str) -> Result<Option<String>, String> {
        find(family).map_err(unknown)
    }

    fn stays(&self, family: &str) -> Result<bool, String> {
        stays(family).map_err(unknown)
    }

    fn is_running(&self, family: &str) -> Result<bool, String> {
        is_running(family).map_err(unknown)
    }

    fn remove(&self, package: &str) -> Result<(), String> {
        deploy(&Task::Remove(package))
    }

    fn register(&self, family: &str) -> Result<(), String> {
        deploy(&Task::Register(family))
    }
}

fn unknown(error: SystemError) -> String {
    format!("aplikácie konta sa nedajú zistiť: {error}")
}

fn find(family: &str) -> Result<Option<String>, SystemError> {
    let family = wide(family)?;
    let (mut count, mut length) = (0, 0);
    // SAFETY: `family` je ukončené nulou, `count` a `length` sú miesta na výsledok. Dĺžky sú nula, preto
    // smú byť miesta na mená nulové; vlastnosti balíkov netreba.
    let code = unsafe {
        FindPackagesByPackageFamily(
            family.as_ptr(),
            PACKAGE_FILTER_HEAD,
            &mut count,
            ptr::null_mut(),
            &mut length,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    match code {
        ERROR_SUCCESS => return Ok(None),
        ERROR_INSUFFICIENT_BUFFER => {}
        code => return Err(error(code)),
    }
    let mut names = vec![ptr::null_mut(); count as usize];
    let mut text = vec![0; length as usize];
    // SAFETY: ako vyššie; `names` a `text` majú presne toľko miesta, koľko hovoria `count` a `length`.
    let code = unsafe {
        FindPackagesByPackageFamily(
            family.as_ptr(),
            PACKAGE_FILTER_HEAD,
            &mut count,
            names.as_mut_ptr(),
            &mut length,
            text.as_mut_ptr(),
            ptr::null_mut(),
        )
    };
    if code != ERROR_SUCCESS {
        return Err(error(code));
    }
    // Mená sú v texte za sebou, každé ukončené nulou.
    let first = text.split(|unit| *unit == 0).find(|name| !name.is_empty());
    Ok(first.map(String::from_utf16_lossy))
}

/// Či je balík pripravený pre nové kontá alebo ho má niekto iný.
fn stays(family: &str) -> Result<bool, SystemError> {
    let family = family.to_lowercase();
    let (name, publisher) = family.split_once('_').ok_or(SystemError::UnexpectedType)?;
    let (start, end) = (format!("{name}_"), format!("_{publisher}"));
    let has = |key: &str| {
        let packages = subkeys(&format!(r"{STORE}\{key}"))?;
        let mut packages = packages.iter().map(|package| package.to_lowercase());
        Ok(packages.any(|package| package.starts_with(&start) && package.ends_with(&end)))
    };
    let all = subkeys(STORE)?;
    if all.is_empty() {
        // Zoznam nie je tam, kde ho ZORA pozná; mlčať o tom by znamenalo „nikto ho nemá“.
        return Err(SystemError::UnexpectedType);
    }
    let own = account_sid()?;
    let others = all.iter().map(String::as_str);
    let others =
        others.filter(|sid| *sid != own && PEOPLE.iter().any(|start| sid.starts_with(start)));
    for key in std::iter::once(PREPARED).chain(others) {
        if has(key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn subkeys(key: &str) -> Result<Vec<String>, SystemError> {
    match Key::open(Hive::LocalMachine, key, KEY_ENUMERATE_SUB_KEYS)? {
        Some(key) => key.names(),
        None => Ok(Vec::new()),
    }
}

/// Či beží niektorý proces aplikácie. Procesy iných kont sa otvoriť nedajú a nezáleží na nich.
fn is_running(family: &str) -> Result<bool, SystemError> {
    let own = |id| family_of(id).is_some_and(|other| other.eq_ignore_ascii_case(family));
    let running = processes()?.into_iter().any(|entry| {
        let name = entry.szExeFile.split(|unit| *unit == 0).next();
        let name = String::from_utf16_lossy(name.unwrap_or_default());
        let helper = HELPERS.iter().any(|own| own.eq_ignore_ascii_case(&name));
        !helper && own(entry.th32ProcessID)
    });
    Ok(running)
}

fn family_of(process: u32) -> Option<String> {
    // SAFETY: volanie nemá podmienky.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: proces je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut name = [0; MAX_FAMILY];
    let mut length = MAX_FAMILY as u32;
    // SAFETY: proces je otvorený, `name` je miesto na výsledok a `length` jeho skutočná dĺžka.
    let code =
        unsafe { GetPackageFamilyName(handle.as_raw_handle(), &mut length, name.as_mut_ptr()) };
    // Obyčajný program balík nemá. Dĺžka je aj s ukončovacou nulou.
    let name = name.get(..(length as usize).saturating_sub(1));
    name.filter(|_| code == ERROR_SUCCESS)
        .map(String::from_utf16_lossy)
}

/// Čo má Windows s balíkom urobiť, vždy iba pre konto, pod ktorým program beží.
enum Task<'a> {
    /// Odobrať balík s týmto celým menom.
    Remove(&'a str),
    /// Vrátiť balík tejto rodiny, ktorý v počítači ostal. Nič sa nesťahuje.
    Register(&'a str),
}

fn deploy(task: &Task<'_>) -> Result<(), String> {
    let work = || {
        let manager = PackageManager::new()?;
        let work = match task {
            Task::Remove(package) => manager.RemovePackageAsync(&HSTRING::from(*package))?,
            Task::Register(family) => manager.RegisterPackageByFamilyNameAndOptionalPackagesAsync(
                &HSTRING::from(*family),
                None,
                // Zatvoriť bežiacu aplikáciu smie Windows iba na výslovnú žiadosť.
                DeploymentOptions::None,
                None,
                None,
            )?,
        };
        let start = Instant::now();
        // Kým Windows pracuje, stav je nula, po úspechu jedna.
        while work.Status()?.0 == 0 && start.elapsed() < LIMIT {
            sleep(STEP);
        }
        match work.Status()?.0 {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(work.ErrorCode()?.into()),
        }
    };
    match work() {
        Ok(true) => Ok(()),
        Ok(false) => Err("Windows to nedokončil načas a môže ešte pracovať".to_owned()),
        Err(error) => {
            let error: windows::core::Error = error;
            Err(format!("Windows hlási chybu: {error}"))
        }
    }
}
