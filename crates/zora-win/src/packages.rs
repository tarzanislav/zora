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
use windows_sys::Win32::Foundation::{
    ERROR_INSTALL_PACKAGE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_NOT_FOUND, ERROR_SUCCESS,
};
use windows_sys::Win32::Storage::Packaging::Appx::{
    FindPackagesByPackageFamily, GetPackageFamilyName, GetStagedPackagePathByFullName,
    PACKAGE_FILTER_HEAD,
};
use windows_sys::Win32::System::Registry::KEY_ENUMERATE_SUB_KEYS;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use zora_core::apps::Packages;
use zora_core::catalog::Hive;
use zora_core::system::SystemError;

use crate::error::{error, wide};
use crate::process::processes;
use crate::registry::Key;

/// Balíky, ktoré čakajú na nové kontá. Zdokumentovaná cesta k tomuto zoznamu chce práva správcu. Kľúč
/// Microsoft neopisuje, preto sa iba číta a podľa neho sa nič nemení, iba upozorňuje.
const PREPARED: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Appx\AppxAllUserStore\Applications";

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

    fn is_prepared(&self, family: &str) -> Result<bool, String> {
        is_prepared(family).map_err(unknown)
    }

    fn is_staged(&self, package: &str) -> Result<bool, String> {
        is_staged(package).map_err(unknown)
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

fn is_prepared(family: &str) -> Result<bool, SystemError> {
    let family = family.to_lowercase();
    let (name, publisher) = family.split_once('_').ok_or(SystemError::UnexpectedType)?;
    let (start, end) = (format!("{name}_"), format!("_{publisher}"));
    let Some(all) = Key::open(Hive::LocalMachine, PREPARED, KEY_ENUMERATE_SUB_KEYS)? else {
        // Zoznam nie je tam, kde ho ZORA pozná; to ešte neznamená, že je prázdny.
        return Err(SystemError::Other("zoznam pre nové kontá chýba".to_owned()));
    };
    let mut names = all.names()?.into_iter().map(|name| name.to_lowercase());
    Ok(names.any(|name| name.starts_with(&start) && name.ends_with(&end)))
}

fn is_staged(package: &str) -> Result<bool, SystemError> {
    let package = wide(package)?;
    let mut length = 0;
    // SAFETY: `package` je ukončené nulou a `length` je miesto na výsledok. Dĺžka je nula, preto smie byť
    // miesto na cestu nulové.
    let code =
        unsafe { GetStagedPackagePathByFullName(package.as_ptr(), &mut length, ptr::null_mut()) };
    match code {
        ERROR_SUCCESS | ERROR_INSUFFICIENT_BUFFER => Ok(true),
        ERROR_NOT_FOUND | ERROR_INSTALL_PACKAGE_NOT_FOUND => Ok(false),
        code => Err(error(code)),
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
