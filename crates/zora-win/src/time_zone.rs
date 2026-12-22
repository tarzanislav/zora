//! Časové pásmo a automatický letný čas.

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, SYSTEMTIME};
use windows_sys::Win32::Security::SE_TIME_ZONE_NAME;
use windows_sys::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, GetDynamicTimeZoneInformation,
    SetDynamicTimeZoneInformation, TIME_ZONE_ID_INVALID,
};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::state::TimeZoneState;
use zora_core::system::SystemError;

use crate::error::{check, check_bool, error, last_code, wide};
use crate::privilege::Privilege;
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
    let _privilege = Privilege::enable(SE_TIME_ZONE_NAME)?;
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
    if let Some(RegistryData::String(link)) = registered(id, value)? {
        let link = wide(&link)?;
        if let Some(start) = name.get_mut(..link.len()) {
            start.copy_from_slice(&link);
        }
    }
    Ok(())
}

/// Názov, pod akým pásmo ukazujú Nastavenia, napríklad „(UTC+01:00) Belehrad, Bratislava…“. Je
/// v jazyku, v akom sa Windows nainštaloval. Nepovinný údaj, preto chyba nič nezastaví.
pub(crate) fn display_name(id: &str) -> Option<String> {
    match registered(id, "Display") {
        Ok(Some(RegistryData::String(name))) if !name.is_empty() => Some(name),
        _ => None,
    }
}

/// Údaj, ktorý má Windows o pásme uložený.
fn registered(id: &str, value: &str) -> Result<Option<RegistryData>, SystemError> {
    let key = format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{id}");
    registry::read(Hive::LocalMachine, &key, value)
}

/// Označenie pásma. Pole nemusí byť ukončené nulou, preto sa berie najviac celé.
fn id(zone: &DYNAMIC_TIME_ZONE_INFORMATION) -> String {
    let units = zone.TimeZoneKeyName;
    let end = units.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&units[..end.unwrap_or(units.len())])
}
