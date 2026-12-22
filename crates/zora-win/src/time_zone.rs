//! Časové pásmo a automatický letný čas.

use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_NOT_ALL_ASSIGNED, HANDLE, LUID, SYSTEMTIME,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_TIME_ZONE_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, GetDynamicTimeZoneInformation,
    SetDynamicTimeZoneInformation, TIME_ZONE_ID_INVALID,
};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::state::TimeZoneState;
use zora_core::system::SystemError;

use crate::error::{check, check_bool, error, last_code, wide};
use crate::registry;

pub(crate) fn read() -> Result<TimeZoneState, SystemError> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: `zone` je miesto na výsledok.
    if unsafe { GetDynamicTimeZoneInformation(&mut zone) } == TIME_ZONE_ID_INVALID {
        return Err(error(last_code()));
    }
    // Príznak sám letný čas nevypína, iba zmrazí jeho dátumy; vypnutý je, až keď dátumy chýbajú.
    // Zmrazené dátumy by záznam nezachytil a pri vrátení by sa stratili.
    if zone.DynamicDaylightTimeDisabled && zone.StandardDate.wMonth != 0 {
        return Err(SystemError::Other(
            "počítač má vlastné dátumy letného času, ktoré by sa nedali vrátiť".to_owned(),
        ));
    }
    Ok(TimeZoneState {
        id: id(&zone),
        automatic_daylight_saving: !zone.DynamicDaylightTimeDisabled,
    })
}

pub(crate) fn write(wanted: &TimeZoneState) -> Result<(), SystemError> {
    let mut zone = find(&wanted.id)?;
    set_name(&mut zone.StandardName, &wanted.id, "MUI_Std")?;
    set_name(&mut zone.DaylightName, &wanted.id, "MUI_Dlt")?;
    zone.DynamicDaylightTimeDisabled = !wanted.automatic_daylight_saving;
    if !wanted.automatic_daylight_saving {
        // rovnako ako tzutil: bez dátumov a bez posunu
        zone.DaylightName = zone.StandardName;
        zone.DaylightBias = 0;
        zone.StandardDate = SYSTEMTIME::default();
        zone.DaylightDate = SYSTEMTIME::default();
    }
    let _privilege = TimeZonePrivilege::enable()?;
    // SAFETY: `zone` je úplná štruktúra, ktorú vyplnil Windows, a volanie prežije.
    check_bool(unsafe { SetDynamicTimeZoneInformation(&zone) })
}

/// Úplné údaje pásma podľa označenia.
fn find(wanted: &str) -> Result<DYNAMIC_TIME_ZONE_INFORMATION, SystemError> {
    for index in 0.. {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // SAFETY: `zone` je miesto na výsledok; poradie mimo zoznamu ohlási ERROR_NO_MORE_ITEMS.
        match unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) } {
            ERROR_NO_MORE_ITEMS => break,
            code => check(code)?,
        }
        if id(&zone) == wanted {
            return Ok(zone);
        }
    }
    Err(SystemError::Other(format!(
        "Windows časové pásmo „{wanted}“ nepozná"
    )))
}

/// Názov pásma nahradí odkazom na preklad, aby sa po zmene jazyka Windows zobrazil správne. Ukladá
/// ho tak aj Windows. Ak odkaz chýba, ostane názov v dnešnom jazyku.
fn set_name(name: &mut [u16; 32], id: &str, value: &str) -> Result<(), SystemError> {
    let key = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{id}");
    if let Some(RegistryData::String(link)) = registry::read(Hive::LocalMachine, &key, value)? {
        let link = wide(&link)?;
        if let Some(start) = name.get_mut(..link.len()) {
            start.copy_from_slice(&link);
        }
    }
    Ok(())
}

/// Označenie pásma. Pole nemusí byť ukončené nulou, preto sa berie najviac celé.
fn id(zone: &DYNAMIC_TIME_ZONE_INFORMATION) -> String {
    let units = zone.TimeZoneKeyName;
    let end = units.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&units[..end.unwrap_or(units.len())])
}

/// Otvorené oprávnenia programu; zatvoria sa samy.
struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: otvoril ho OpenProcessToken, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { CloseHandle(self.0) };
    }
}

/// Právo meniť časové pásmo. Je zapnuté, iba kým táto hodnota žije; potom sa vráti pôvodný stav.
struct TimeZonePrivilege {
    token: Token,
    previous: TOKEN_PRIVILEGES,
}

impl TimeZonePrivilege {
    fn enable() -> Result<Self, SystemError> {
        // SAFETY: volanie nemá podmienky; vracia stálu značku tohto programu, nezatvára sa.
        let process = unsafe { GetCurrentProcess() };
        let mut handle: HANDLE = ptr::null_mut();
        let access = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
        // SAFETY: `process` je platný a `handle` je miesto na výsledok.
        check_bool(unsafe { OpenProcessToken(process, access, &mut handle) })?;
        let token = Token(handle);

        let mut luid = LUID::default();
        // SAFETY: názov práva je konštanta ukončená nulou, prázdny počítač je tento a `luid` je
        // miesto na výsledok.
        check_bool(unsafe { LookupPrivilegeValueW(ptr::null(), SE_TIME_ZONE_NAME, &mut luid) })?;

        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut needed = 0;
        // SAFETY: token je otvorený s právom na zmenu, `wanted` má jednu položku podľa
        // `PrivilegeCount` a `previous` pojme práve jednu, čo hovorí aj uvedená dĺžka.
        let result = unsafe {
            AdjustTokenPrivileges(
                token.0,
                0,
                &wanted,
                size_of::<TOKEN_PRIVILEGES>() as u32,
                &mut previous,
                &mut needed,
            )
        };
        // Funkcia ohlási úspech, aj keď konto právo nemá; prezradí to až kód.
        let code = last_code();
        if result == 0 || code == ERROR_NOT_ALL_ASSIGNED {
            return Err(error(code));
        }
        Ok(Self { token, previous })
    }
}

impl Drop for TimeZonePrivilege {
    fn drop(&mut self) {
        // Ak bolo právo zapnuté už predtým, `previous` je prázdny a nič sa nezmení.
        // SAFETY: token je ešte otvorený, `previous` vyplnil Windows a ostatné ukazovatele smú
        // byť nulové, lebo pôvodný stav sa už nepýta.
        unsafe {
            AdjustTokenPrivileges(
                self.token.0,
                0,
                &self.previous,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
    }
}
