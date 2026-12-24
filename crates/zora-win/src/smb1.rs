//! Protokol SMB 1 ako voliteľná súčasť Windows: stav, odobratie, vrátenie a stopy po jeho používaní.
//!
//! S právami správcu ide všetko cez DISM API, ktoré vie aj to, čo čaká na reštart. Bez nich stav povie
//! WMI.

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::mem::transmute;
use std::ptr;

use windows_sys::Win32::Foundation::{E_ACCESSDENIED, ERROR_SUCCESS_REBOOT_REQUIRED, HANDLE};
use windows_sys::Win32::System::Registry::KEY_QUERY_VALUE;
use windows_sys::core::{BOOL, HRESULT, PCWSTR, s, w};
use zora_core::catalog::Hive;
use zora_core::smb1::{Part, Smb1};
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::diagnostics::has_event;
use crate::drive;
use crate::error::wide;
use crate::library::{Function, function};
use crate::process::{is_administrator, system_folder};
use crate::registry::Key;
use crate::security::wide_path;
use crate::wmi;

/// Windows, ktorý práve beží, nie obraz na disku.
const ONLINE: PCWSTR = w!("DISM_{53BFAE52-B167-4E2F-A258-0A37B57FF845}");
/// Súčasť s týmto názvom Windows nepozná.
const UNKNOWN_FEATURE: HRESULT = 0x800F_080C_u32.cast_signed();
/// Zmena je hotová, platiť však bude až po reštarte.
const RESTART: HRESULT = (0x8007_0000 | ERROR_SUCCESS_REBOOT_REQUIRED).cast_signed();

/// Priečinky a tlačiarne, ktoré počítač zdieľa; za každú je tu jedna hodnota.
const SHARES: &str = r"SYSTEM\CurrentControlSet\Services\LanmanServer\Shares";
/// Udalosť klienta: iné zariadenie chcelo SMB 1.
const CLIENT_LOG: PCWSTR = w!("Microsoft-Windows-SmbClient/Security");
const CLIENT_EVENT: PCWSTR = w!("*[System[(EventID=32002)]]");

type Initialize = unsafe extern "system" fn(i32, PCWSTR, PCWSTR) -> HRESULT;
type Open = unsafe extern "system" fn(PCWSTR, PCWSTR, PCWSTR, *mut u32) -> HRESULT;
type Close = unsafe extern "system" fn(u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;
type Delete = unsafe extern "system" fn(*const c_void) -> HRESULT;
type GetInfo =
    unsafe extern "system" fn(u32, PCWSTR, PCWSTR, i32, *mut *mut FeatureInfo) -> HRESULT;
type Disable = unsafe extern "system" fn(
    u32,
    PCWSTR,
    PCWSTR,
    BOOL,
    HANDLE,
    *const c_void,
    *const c_void,
) -> HRESULT;
type Enable = unsafe extern "system" fn(
    u32,
    PCWSTR,
    PCWSTR,
    i32,
    BOOL,
    *const PCWSTR,
    u32,
    BOOL,
    HANDLE,
    *const c_void,
    *const c_void,
) -> HRESULT;

/// Začiatok `DismFeatureInfo`; ostatné údaje netreba.
#[repr(C, packed)]
struct FeatureInfo {
    name: PCWSTR,
    state: i32,
}

fn dism(name: windows_sys::core::PCSTR) -> Result<Function, SystemError> {
    // SAFETY: volajú to iba riadky nižšie so stálym názvom ukončeným nulou.
    unsafe { function("dismapi.dll", name) }
}

/// Výsledok volania; `true` znamená, že na dokončenie treba reštart.
fn check(code: HRESULT) -> Result<bool, SystemError> {
    match code {
        E_ACCESSDENIED => Err(SystemError::Denied),
        RESTART => Ok(true),
        0.. => Ok(code == ERROR_SUCCESS_REBOOT_REQUIRED.cast_signed()),
        _ => Err(SystemError::Other(format!(
            "Windows súčasť SMB 1 nezmenil, chyba {code:#010x}"
        ))),
    }
}

/// Otvorené spojenie s DISM; zatvorí sa samo.
pub(crate) struct Session(u32);

impl Session {
    pub(crate) fn open() -> Result<Self, SystemError> {
        // SAFETY: DismInitialize má podľa Microsoftu presne tento typ.
        let initialize = unsafe { transmute::<Function, Initialize>(dism(s!("DismInitialize"))?) };
        // DISM vie používať dočasný priečinok a spúšťa si pomocný program s právami správcu. V priečinku,
        // ktorý určuje konto, by mu niekto mohol podstrčiť knižnicu; do System32 zapíše iba správca.
        let folder = wide_path(system_folder()?.as_os_str())?;
        // SAFETY: nula znamená, že sa zapisujú iba chyby, nulový ukazovateľ je predvolené miesto na ne
        // a `folder` je ukončený nulou.
        check(unsafe { initialize(0, ptr::null(), folder.as_ptr()) })?;
        // SAFETY: DismOpenSession má podľa Microsoftu presne tento typ.
        let open = unsafe { transmute::<Function, Open>(dism(s!("DismOpenSession"))?) };
        let mut session = 0;
        // SAFETY: `ONLINE` je ukončený nulou a `session` je miesto na výsledok; ostatné smie byť nulové.
        let opened = unsafe { open(ONLINE, ptr::null(), ptr::null(), &mut session) };
        let session = Self(session);
        check(opened)?;
        Ok(session)
    }

    /// Stav podľa DISM: 2 vypnutá, 3 vypnutá a bez súborov, 4 nainštalovaná, 5 sa po reštarte nainštaluje,
    /// 7 nainštalovaná sčasti. Súčasť, ktorú Windows nepozná, má nulu.
    fn state(&self, part: Part) -> Result<i32, SystemError> {
        let name = wide(part.name())?;
        // SAFETY: DismGetFeatureInfo má podľa Microsoftu presne tento typ.
        let get = unsafe { transmute::<Function, GetInfo>(dism(s!("DismGetFeatureInfo"))?) };
        let mut info: *mut FeatureInfo = ptr::null_mut();
        // SAFETY: spojenie je otvorené, `name` je ukončený nulou, balík sa neurčuje a `info` je miesto
        // na výsledok.
        let code = unsafe { get(self.0, name.as_ptr(), ptr::null(), 0, &mut info) };
        if code == UNKNOWN_FEATURE {
            return Ok(0);
        }
        check(code)?;
        if info.is_null() {
            return Err(SystemError::UnexpectedType);
        }
        // SAFETY: po úspechu `info` ukazuje na vyplnenú štruktúru, ktorej začiatok má tento tvar.
        let state = unsafe { ptr::read_unaligned(info) }.state;
        // SAFETY: DismDelete má podľa Microsoftu presne tento typ.
        let delete = unsafe { transmute::<Function, Delete>(dism(s!("DismDelete"))?) };
        // SAFETY: pamäť pridelil DISM na uvoľnenie týmto volaním a ďalej sa nepoužije.
        let _ = unsafe { delete(info.cast()) };
        Ok(state)
    }

    /// Či je zapnutá alebo po reštarte bude. Ktorá sa po ňom odoberie, sa počíta za vypnutú.
    fn is_on(&self, part: Part) -> Result<bool, SystemError> {
        Ok(matches!(self.state(part)?, 4 | 5 | 7))
    }

    fn read(&self) -> Result<Smb1, SystemError> {
        let mut parts = BTreeSet::new();
        for part in Part::ALL {
            if self.is_on(part)? {
                parts.insert(part);
            }
        }
        Ok(Smb1(parts))
    }

    fn disable(&self, part: Part) -> Result<bool, SystemError> {
        let name = wide(part.name())?;
        // SAFETY: DismDisableFeature má podľa Microsoftu presne tento typ.
        let disable = unsafe { transmute::<Function, Disable>(dism(s!("DismDisableFeature"))?) };
        // SAFETY: spojenie je otvorené a `name` je ukončený nulou. Súbory sa neodstraňujú, zrušenie
        // ani priebeh sa nepoužívajú, tie ukazovatele smú byť nulové.
        check(unsafe {
            disable(
                self.0,
                name.as_ptr(),
                ptr::null(),
                0,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
            )
        })
    }

    /// Zapne časť aj s hlavnou, bez ktorej by nefungovala.
    fn enable(&self, part: Part) -> Result<bool, SystemError> {
        let without_files = self.state(part)? == 3;
        let name = wide(part.name())?;
        // SAFETY: DismEnableFeature má podľa Microsoftu presne tento typ.
        let enable = unsafe { transmute::<Function, Enable>(dism(s!("DismEnableFeature"))?) };
        // SAFETY: ako pri `disable`; vlastný zdroj súborov sa neurčuje a jeho počet je nula.
        let done = check(unsafe {
            enable(
                self.0,
                name.as_ptr(),
                ptr::null(),
                0,
                0,
                ptr::null(),
                0,
                1,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
            )
        });
        match done {
            Err(error) if without_files => Err(SystemError::Other(format!(
                "súbory SMB 1 už v počítači nie sú a Windows ich nestiahol ({error})"
            ))),
            done => done,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(close) = dism(s!("DismCloseSession")) {
            // SAFETY: DismCloseSession má podľa Microsoftu presne tento typ.
            let close = unsafe { transmute::<Function, Close>(close) };
            // SAFETY: spojenie patrí iba tejto hodnote a zatvára sa raz; neplatné číslo DISM odmietne.
            unsafe { close(self.0) };
        }
        if let Ok(shutdown) = dism(s!("DismShutdown")) {
            // SAFETY: DismShutdown má podľa Microsoftu presne tento typ.
            let shutdown = unsafe { transmute::<Function, Shutdown>(shutdown) };
            // SAFETY: patrí k úspešnému DismInitialize a volá sa raz.
            unsafe { shutdown() };
        }
    }
}

pub(crate) fn read() -> Result<Reading, SystemError> {
    let parts = if is_administrator()? {
        Session::open()?.read()?
    } else {
        listed()?
    };
    Ok(Reading::Found(State::Smb1(parts)))
}

/// Stav bez práv správcu.
pub(crate) fn listed() -> Result<Smb1, SystemError> {
    let question =
        "SELECT Name, InstallState FROM Win32_OptionalFeature WHERE Name LIKE 'SMB1Protocol%'";
    let features = wmi::query(r"root\cimv2", question, |row| {
        Some((row.text("Name")?, row.number("InstallState")?))
    })?;
    let is_on = |part: &Part| {
        let mut features = features.iter();
        features.any(|(name, state)| name.eq_ignore_ascii_case(part.name()) && *state == 1)
    };
    Ok(Smb1(Part::ALL.into_iter().filter(is_on).collect()))
}

/// Zapne presne tieto časti. Zmena platí po reštarte.
pub(crate) fn write(wanted: &Smb1) -> Result<(), SystemError> {
    let session = Session::open()?;
    if wanted.0.is_empty() {
        // S hlavnou časťou odídu aj ostatné.
        return session.disable(Part::Protocol).map(|_| ());
    }
    for part in &wanted.0 {
        if !session.is_on(*part)? {
            session.enable(*part)?;
        }
    }
    // S hlavnou časťou sa mohlo zapnúť aj to, čo predtým zapnuté nebolo.
    for part in Part::ALL {
        if !wanted.0.contains(&part) && session.is_on(part)? {
            session.disable(part)?;
        }
    }
    Ok(())
}

/// Čo ešte môže SMB 1 používať. Nič nájdené nie je dôkaz, že ho nepoužíva nikto.
pub(crate) fn traces() -> Result<Vec<&'static str>, SystemError> {
    let mut found = Vec::new();
    // SAFETY: oba texty sú stále a ukončené nulou.
    if unsafe { has_event(CLIENT_LOG, CLIENT_EVENT) }? {
        found.push("Windows zapísal, že ho chcelo iné zariadenie");
    }
    if drive::has_connection() {
        found.push("je pripojený sieťový disk, priečinok alebo tlačiareň");
    }
    let shares = Key::open(Hive::LocalMachine, SHARES, KEY_QUERY_VALUE)?;
    if shares.map_or(Ok(false), |key| {
        key.value_names().map(|all| !all.is_empty())
    })? {
        found.push("počítač zdieľa priečinok alebo tlačiareň");
    }
    Ok(found)
}

/// Čo našla, jednou vetou.
pub(crate) fn remark() -> Option<String> {
    Some(match traces() {
        Ok(found) if found.is_empty() => {
            "Stopy po používaní sa nenašli, istota to však nie je".to_owned()
        }
        Ok(found) => format!(
            "Pozor, niečo ho ešte môže používať: {}. Najprv over, že to zvládne novší SMB",
            found.join(", ")
        ),
        Err(error) => format!("Či ho ešte niečo používa, sa zistiť nedá: {error}"),
    })
}

/// Pre návrh: či vidno nejakú stopu. Či je protokol zapnutý, sa tu nepýta, trvalo by to dlhšie.
pub(crate) fn is_used() -> Option<bool> {
    traces().ok().map(|found| !found.is_empty())
}
