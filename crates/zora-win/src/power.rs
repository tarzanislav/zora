//! Napájanie: jedno nastavenie vo všetkých plánoch, v sieti aj na batérii.

use std::collections::BTreeMap;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, LocalFree};
use windows_sys::Win32::System::Power::{
    ACCESS_SCHEME, GetPwrCapabilities, GetSystemPowerStatus, POWER_PLATFORM_ROLE_V2,
    PlatformRoleDesktop, PlatformRoleMobile, PlatformRoleSlate, PlatformRoleWorkstation,
    PowerDeterminePlatformRoleEx, PowerEnumerate, PowerGetActiveScheme, PowerReadACValueIndex,
    PowerReadDCValueIndex, PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex,
    SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::HKEY;
use windows_sys::core::GUID;
use zora_core::computer::Battery;
use zora_core::state::{PowerValues, State};
use zora_core::system::{Reading, SystemError};

use crate::error::{check, check_bool, error};

/// `BatteryFlag`: počítač batériu nemá.
const NO_BATTERY: u8 = 128;
/// `BatteryFlag`: nevie sa. Hodnoty napájania na batérii sa vtedy berú do úvahy.
const UNKNOWN_BATTERY: u8 = 255;

/// Nastavenie „Úsporný režim“ karty Wi-Fi.
pub(crate) const WIFI: &str = "12bbebe6-58d6-4636-95bb-3217ef867c1a";

type ReadValue =
    unsafe extern "system" fn(HKEY, *const GUID, *const GUID, *const GUID, *mut u32) -> u32;
type WriteValue =
    unsafe extern "system" fn(HKEY, *const GUID, *const GUID, *const GUID, u32) -> u32;

pub(crate) fn read(subgroup: &str, setting: &str) -> Result<Reading, SystemError> {
    read_plans(subgroup, setting, has_battery()?)
}

/// Prečíta všetky plány; hodnoty na batérii iba vtedy, keď `battery`.
pub(crate) fn read_plans(
    subgroup: &str,
    setting: &str,
    battery: bool,
) -> Result<Reading, SystemError> {
    let (subgroup, setting) = (parse(subgroup)?, parse(setting)?);
    let value = |function: ReadValue, plan: &GUID| read_value(function, plan, &subgroup, &setting);
    let mut plans = BTreeMap::new();
    for plan in plan_ids()? {
        let ac = value(PowerReadACValueIndex, &plan)?;
        if ac.is_none() {
            return Ok(Reading::Absent(
                "toto nastavenie napájania na počítači nie je".to_owned(),
            ));
        }
        let dc = if battery {
            value(PowerReadDCValueIndex, &plan)?
        } else {
            None
        };
        plans.insert(format(&plan), PowerValues { ac, dc });
    }
    Ok(Reading::Found(State::Power(plans)))
}

pub(crate) fn write(
    subgroup: &str,
    setting: &str,
    plans: &BTreeMap<String, PowerValues>,
) -> Result<(), SystemError> {
    let (subgroup, setting) = (parse(subgroup)?, parse(setting)?);
    let store = |function: WriteValue, plan: &GUID, value: Option<u32>| {
        value.map_or(Ok(()), |value| {
            // SAFETY: `function` je jedna z dvoch funkcií PowerWrite…; nulový koreň vyžaduje
            // Microsoft a všetky GUID volanie prežijú.
            check(unsafe { function(ptr::null_mut(), plan, &subgroup, &setting, value) })
        })
    };
    for (plan, values) in plans {
        let plan = parse(plan)?;
        store(PowerWriteACValueIndex, &plan, values.ac)?;
        store(PowerWriteDCValueIndex, &plan, values.dc)?;
    }
    // Zmena plánu, ktorý sa práve používa, platí až po jeho novom zapnutí.
    let active = active_plan()?;
    if plans.contains_key(&format(&active)) {
        // SAFETY: nulový koreň vyžaduje Microsoft a `active` volanie prežije.
        check(unsafe { PowerSetActiveScheme(ptr::null_mut(), &active) })?;
    }
    Ok(())
}

/// `None`, keď nastavenie na počítači nie je.
fn read_value(
    function: ReadValue,
    plan: &GUID,
    subgroup: &GUID,
    setting: &GUID,
) -> Result<Option<u32>, SystemError> {
    let mut value = 0;
    // SAFETY: `function` je jedna z dvoch funkcií PowerRead…; nulový koreň vyžaduje Microsoft,
    // všetky GUID volanie prežijú a `value` je miesto na výsledok.
    match unsafe { function(ptr::null_mut(), plan, subgroup, setting, &mut value) } {
        ERROR_FILE_NOT_FOUND => Ok(None),
        code => check(code).map(|()| Some(value)),
    }
}

/// Všetky plány napájania na počítači.
fn plan_ids() -> Result<Vec<GUID>, SystemError> {
    let mut plans = Vec::new();
    for index in 0.. {
        let mut plan = GUID::from_u128(0);
        let mut size = size_of_val(&plan) as u32;
        // SAFETY: nulové ukazovatele pri ACCESS_SCHEME vyžaduje Microsoft; `size` je skutočná
        // dĺžka `plan` a GUID môže mať ľubovoľný obsah.
        let code = unsafe {
            PowerEnumerate(
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ACCESS_SCHEME,
                index,
                (&raw mut plan).cast(),
                &mut size,
            )
        };
        if code == ERROR_NO_MORE_ITEMS {
            break;
        }
        check(code)?;
        plans.push(plan);
    }
    Ok(plans)
}

/// Označenie zapnutého plánu.
pub(crate) fn active() -> Result<String, SystemError> {
    active_plan().map(|plan| format(&plan))
}

fn active_plan() -> Result<GUID, SystemError> {
    let mut plan: *mut GUID = ptr::null_mut();
    // SAFETY: nulový koreň vyžaduje Microsoft a `plan` je miesto na výsledok.
    check(unsafe { PowerGetActiveScheme(ptr::null_mut(), &mut plan) })?;
    if plan.is_null() {
        return Err(error(ERROR_FILE_NOT_FOUND));
    }
    // SAFETY: po úspechu `plan` ukazuje na jeden platný GUID, ktorý sa tu iba skopíruje.
    let active = unsafe { *plan };
    // SAFETY: pamäť pridelil Windows, podľa Microsoftu sa uvoľňuje cez LocalFree a ďalej sa už
    // nepoužije.
    unsafe { LocalFree(plan.cast()) };
    Ok(active)
}

fn status() -> Result<SYSTEM_POWER_STATUS, SystemError> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` je miesto na výsledok.
    check_bool(unsafe { GetSystemPowerStatus(&mut status) })?;
    Ok(status)
}

fn has_battery() -> Result<bool, SystemError> {
    Ok(status()?.BatteryFlag != NO_BATTERY)
}

/// Batéria pre prehľad počítača; `None`, keď sa nevie, či nejaká je.
pub(crate) fn battery() -> Option<Battery> {
    let status = status().ok()?;
    match status.BatteryFlag {
        NO_BATTERY => Some(Battery::Missing),
        UNKNOWN_BATTERY => None,
        _ => {
            let percent = status.BatteryLifePercent;
            Some(Battery::Present((percent <= 100).then_some(percent)))
        }
    }
}

/// Či je to podľa výrobcu notebook alebo tablet; `None` pri serveri a keď to výrobca nepovedal.
#[allow(non_upper_case_globals)] // názvy určil Microsoft
pub(crate) fn is_portable() -> Option<bool> {
    // SAFETY: volanie nemá podmienky, iba vráti číslo.
    let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
    match role {
        PlatformRoleMobile | PlatformRoleSlate => Some(true),
        PlatformRoleDesktop | PlatformRoleWorkstation => Some(false),
        _ => None,
    }
}

fn capabilities() -> Option<SYSTEM_POWER_CAPABILITIES> {
    let mut capabilities = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: `capabilities` je miesto na výsledok.
    let known = unsafe { GetPwrCapabilities(&mut capabilities) };
    known.then_some(capabilities)
}

/// Či počítač spí v režime Modern Standby (S0).
pub(crate) fn has_modern_standby() -> Option<bool> {
    capabilities().map(|capabilities| capabilities.AoAc)
}

/// Či počítač vie hibernovať a či je na to pripravený súbor. Bez neho niet ani rýchleho spustenia.
pub(crate) fn hibernation() -> Option<(bool, bool)> {
    capabilities().map(|capabilities| (capabilities.SystemS4, capabilities.HiberFilePresent))
}

/// GUID v tvare `381b4222-f694-41f0-9685-ff5bb260df2e`.
fn parse(text: &str) -> Result<GUID, SystemError> {
    u128::from_str_radix(&text.replace('-', ""), 16)
        .map(GUID::from_u128)
        .map_err(|_| SystemError::UnexpectedType)
}

/// Opak [`parse`], malými písmenami.
fn format(guid: &GUID) -> String {
    let [a, b, rest @ ..] = guid.data4;
    let rest = rest.map(|byte| format!("{byte:02x}")).concat();
    format!(
        "{:08x}-{:04x}-{:04x}-{a:02x}{b:02x}-{rest}",
        guid.data1, guid.data2, guid.data3
    )
}
