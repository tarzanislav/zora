//! Ochrana disku s Windows a bod obnovenia.

use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_SERVICE_DISABLED, ERROR_SUCCESS,
};
use windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
use windows_sys::Win32::System::Registry::KEY_QUERY_VALUE;
use windows_sys::Win32::System::Restore::{
    BEGIN_SYSTEM_CHANGE, END_SYSTEM_CHANGE, MODIFY_SETTINGS, RESTOREPOINTINFO_EVENT_TYPE,
    RESTOREPOINTINFOW, STATEMGRSTATUS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CLEANBOOT};
use windows_sys::core::{BOOL, s};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::restore_point::{Point, Protection, fresh, is_added, parse_time};
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::error::{check_bool, error};
use crate::library::function;
use crate::names::local_time;
use crate::process::is_administrator;
use crate::registry::{self, Key};
use crate::{volume, wmi};

const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore";
const SYSTEM_RESTORE: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
/// Zväzky, ktoré Windows chráni. Bežné konto kľúč prečítať nesmie.
const CLIENTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SPP\Clients";
const RESTORE: &str = "{09F7EDC5-294E-4180-AF6A-FB0E6A0E9513}";
const MAX_CLIENTS: u32 = 64 * 1024;

const NAMESPACE: &str = r"root\default";
const CLASS: &str = "SystemRestore";

/// Pod týmto názvom uvidí človek bod v Obnovovaní systému.
const TITLE: &str = "ZORA: pred zmenami";

const OFF: &str = "ochrana disku s Windows je vypnutá, bez nej bod nevznikne; zapneš ju \
                   v Nastaveniach, časť Systém, Informácie, Ochrana systému";

/// Ako dlho sa čaká, kým sa nový bod objaví v zozname. Na pomalom disku to trvá najdlhšie.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
const PAUSE: Duration = Duration::from_millis(500);

type SetPoint = unsafe extern "system" fn(*const RESTOREPOINTINFOW, *mut STATEMGRSTATUS) -> BOOL;

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

/// Všetky body v počítači. Bežné konto ich nedostane.
pub(crate) fn points() -> Result<Vec<Point>, SystemError> {
    let question = "SELECT SequenceNumber, CreationTime FROM SystemRestore";
    wmi::query(NAMESPACE, question, |row| {
        Some(Point {
            number: row.number("SequenceNumber")?,
            created: parse_time(&row.text("CreationTime")?)?,
        })
    })
}

/// Či je medzi chránenými zväzkami ten s Windows. `None`: zoznam sa bez práv správcu prečítať nedá.
fn is_protected() -> Result<Option<bool>, SystemError> {
    let clients = match Key::open(Hive::LocalMachine, CLIENTS, KEY_QUERY_VALUE) {
        Ok(Some(key)) => key.get(RESTORE, MAX_CLIENTS)?,
        Ok(None) => None,
        Err(SystemError::Denied) => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some((_, bytes)) = clients else {
        return Ok(Some(false));
    };
    let units: Vec<u16> = (bytes.as_chunks::<2>().0.iter())
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    // Riadok má tvar „\\?\Volume{…}\:(C%3A)“.
    let clients = String::from_utf16_lossy(&units).to_lowercase();
    let volume = system_volume()?.to_lowercase();
    let mut clients = clients.split('\0');
    Ok(Some(clients.any(|client| client.starts_with(&volume))))
}

/// Stále meno zväzku s Windows, napríklad `\\?\Volume{…}\`.
fn system_volume() -> Result<String, SystemError> {
    let root = volume::root()?;
    let mut name = [0; 64];
    // SAFETY: `root` je ukončený nulou, `name` je miesto na výsledok a číslo jeho skutočná dĺžka.
    check_bool(unsafe {
        GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    })?;
    let name = name.split(|unit| *unit == 0).next().unwrap_or_default();
    Ok(String::from_utf16_lossy(name))
}

pub(crate) fn read() -> Result<Reading, SystemError> {
    let policy = registry::read(Hive::LocalMachine, POLICY, "DisableSR")?;
    if matches!(policy, Some(RegistryData::Dword(1))) {
        return Ok(Reading::Absent(
            "body obnovenia vypol správca počítača politikou".to_owned(),
        ));
    }
    let protection = if let Some(on) = is_protected()? {
        Protection {
            on,
            point: Some(fresh(&points()?, now()).is_some()),
        }
    } else {
        // Toto číslo je spoločné pre všetky disky. Bez ochrany disku s Windows sa však nechráni nijaký.
        let common = registry::read(Hive::LocalMachine, SYSTEM_RESTORE, "RPSessionInterval")?;
        Protection {
            on: matches!(common, Some(RegistryData::Dword(1..))),
            point: None,
        }
    };
    Ok(Reading::Found(State::RestorePoint(protection)))
}

/// Bod vie iba vytvoriť a ochranu iba vypnúť. Zapína ju Windows sám s prvým bodom.
pub(crate) fn write(protection: Protection) -> Result<(), SystemError> {
    match protection {
        Protection {
            on: true,
            point: Some(true),
        } => create(),
        Protection { on: false, .. } => disable(),
        Protection { .. } => Err(SystemError::UnexpectedType),
    }
}

/// Prečo bod nevznikne. Vypnutú ochranu Windows s bodom zapne, iba kým sa ešte nikdy nepoužila; kto ju
/// vypol neskôr, tomu ostane vypnutá.
pub(crate) fn obstacle() -> Option<String> {
    let number = |name| match registry::read(Hive::LocalMachine, SYSTEM_RESTORE, name) {
        Ok(Some(RegistryData::Dword(number))) => Some(number),
        _ => None,
    };
    if is_safe_mode() {
        Some("v núdzovom režime Windows body obnovenia nevytvára".to_owned())
    } else if number("SRInitDone") == Some(1) && number("RPSessionInterval") == Some(0) {
        Some(OFF.to_owned())
    } else {
        None
    }
}

fn create() -> Result<(), SystemError> {
    let before = points()?;
    // SAFETY: názov funkcie je stály a ukončený nulou.
    let set = unsafe { function("SrClient.dll", s!("SRSetRestorePointW")) }?;
    // SAFETY: SRSetRestorePointW má podľa Microsoftu presne tento typ.
    let set = unsafe { std::mem::transmute::<crate::library::Function, SetPoint>(set) };
    wmi::with_callbacks(|| {
        let number = change(set, BEGIN_SYSTEM_CHANGE, 0)?;
        // Koniec sa ohlási hneď: bod má zachytiť stav pred zmenami a prerušený beh nenechá nič otvorené.
        // Bod už je na svete, preto o výsledku rozhodne až zoznam.
        let _ = change(set, END_SYSTEM_CHANGE, number);
        Ok(())
    })?;
    // Úspech znamená iba to, že Windows prácu prijal; bod sa v zozname objaví neskôr.
    let deadline = Instant::now() + PATIENCE;
    loop {
        let added = is_added(&before, &points()?);
        if added && is_protected()? == Some(true) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return if added {
                Ok(())
            } else {
                Err(SystemError::Other(
                    "Windows hlási úspech, ale nový bod v zozname nie je".to_owned(),
                ))
            };
        }
        sleep(PAUSE);
    }
}

/// Začiatok alebo koniec zmien; vráti číslo bodu.
fn change(
    set: SetPoint,
    event: RESTOREPOINTINFO_EVENT_TYPE,
    number: i64,
) -> Result<i64, SystemError> {
    let mut description = [0; 256];
    for (place, unit) in description.iter_mut().zip(TITLE.encode_utf16()) {
        *place = unit;
    }
    let point = RESTOREPOINTINFOW {
        dwEventType: event,
        dwRestorePtType: MODIFY_SETTINGS,
        llSequenceNumber: number,
        szDescription: description,
    };
    let mut status = STATEMGRSTATUS::default();
    // SAFETY: `point` je vyplnená štruktúra s názvom ukončeným nulou a `status` je miesto na výsledok.
    let done = unsafe { set(&point, &mut status) };
    let code = status.nStatus;
    match code {
        ERROR_SUCCESS if done != 0 => Ok(status.llSequenceNumber),
        ERROR_ACCESS_DISABLED_BY_POLICY => Err(SystemError::Other(
            "body obnovenia vypol správca počítača politikou".to_owned(),
        )),
        ERROR_SERVICE_DISABLED => Err(SystemError::Other(OFF.to_owned())),
        _ => Err(error(code)),
    }
}

/// Vypne ochranu disku s Windows. Body, ktoré už sú, ostanú.
fn disable() -> Result<(), SystemError> {
    let [letter, ..] = volume::root()?;
    let drive = format!(r"{}:\", String::from_utf16_lossy(&[letter]));
    match wmi::call(NAMESPACE, CLASS, "Disable", ("Drive", &drive))? {
        ERROR_SUCCESS => Ok(()),
        code => Err(error(code)),
    }
}

fn is_safe_mode() -> bool {
    // SAFETY: volanie nemá podmienky.
    unsafe { GetSystemMetrics(SM_CLEANBOOT) != 0 }
}

/// Prečo nový bod netreba.
pub(crate) fn remark() -> Option<String> {
    // Bez práv správcu sa zoznam prečítať nedá, zbytočne by sa naň čakalo.
    if !is_administrator().ok()? {
        return None;
    }
    let point = fresh(&points().ok()?, now())?;
    let [year, month, day, hour, minute, _] = local_time(point.created).ok()?;
    Some(format!(
        "nový bod, lebo ten z {day}. {month}. {year} o {hour}:{minute:02} je mladší ako 24 hodín \
         a Windows ďalší nevytvorí"
    ))
}
