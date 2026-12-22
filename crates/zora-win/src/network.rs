//! Pracovná skupina a názov počítača.
//!
//! Počítač, ktorý patrí do domény alebo organizácie, tieto názvy dostáva od nej. ZORA ich preto na
//! takom počítači nečíta ani nemení.

use std::ptr;

use windows_sys::Win32::NetworkManagement::NetManagement::{
    DSREG_DEVICE_JOIN, NetApiBufferFree, NetFreeAadJoinInformation, NetGetAadJoinInformation,
    NetGetJoinInformation, NetJoinDomain, NetSetupDomainName, NetSetupUnjoined,
    NetSetupUnknownStatus, NetSetupWorkgroupName,
};
use windows_sys::Win32::System::SystemInformation::{
    COMPUTER_NAME_FORMAT, ComputerNameDnsHostname, ComputerNamePhysicalDnsHostname,
    GetComputerNameExW, SetComputerNameExW,
};
use windows_sys::core::PWSTR;
use zora_core::catalog::{Hive, RegistryData};
use zora_core::names::Name;
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::error::{check, check_bool, error, wide};
use crate::registry;
use crate::security::copy_text;

const IN_DOMAIN: &str = "počítač patrí do domény, jeho názov a skupinu určuje jej správca";
const IN_ORGANIZATION: &str =
    "počítač patrí organizácii (Microsoft Entra), jeho názov určuje jej správca";

/// Dnešná pracovná skupina.
pub(crate) fn read_workgroup() -> Result<Reading, SystemError> {
    let (status, name) = join_information()?;
    let reason = match managed(status)? {
        Some(reason) => reason,
        None if status == NetSetupWorkgroupName => {
            return Ok(Reading::Found(State::Name(Name(name))));
        }
        None => "počítač nie je v žiadnej skupine a tento stav by sa nedal vrátiť",
    };
    Ok(Reading::Absent(reason.to_owned()))
}

/// Názov počítača, ktorý je nastavený. Platiť môže až po reštarte, pozri [`active_name`].
///
/// `GetComputerNameExW` ukazuje do reštartu starý názov, a to aj pri druhoch „Physical“; na
/// zostavách 26100 a 26200 to potvrdili skúšky. Nový je dovtedy iba v registri, odkiaľ si ho
/// Windows pri štarte vezme. ZORA ho tam iba číta.
pub(crate) fn read_computer() -> Result<Reading, SystemError> {
    let (status, _) = join_information()?;
    Ok(match managed(status)? {
        Some(reason) => Reading::Absent(reason.to_owned()),
        None => {
            let key = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters";
            let name = match registry::read(Hive::LocalMachine, key, "NV Hostname")? {
                Some(RegistryData::String(name)) => Name(name),
                Some(_) => return Err(SystemError::UnexpectedType),
                None => active_name()?,
            };
            Reading::Found(State::Name(name))
        }
    })
}

/// Názov, pod ktorým počítač práve beží.
pub(crate) fn active_name() -> Result<Name, SystemError> {
    computer_name(ComputerNameDnsHostname).map(Name)
}

pub(crate) fn write_workgroup(name: &Name) -> Result<(), SystemError> {
    let name = wide(&name.0)?;
    // SAFETY: `name` je text ukončený nulou a volanie prežije; nulové ukazovatele znamenajú tento
    // počítač bez konta a hesla a nulové voľby pracovnú skupinu, nie doménu.
    check(unsafe {
        NetJoinDomain(
            ptr::null(),
            name.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            0,
        )
    })
}

pub(crate) fn write_computer(name: &Name) -> Result<(), SystemError> {
    let name = wide(&name.0)?;
    // SAFETY: `name` je text ukončený nulou a volanie prežije.
    check_bool(unsafe { SetComputerNameExW(ComputerNamePhysicalDnsHostname, name.as_ptr()) })
}

/// Prečo názvy určuje niekto iný než človek pri počítači.
fn managed(status: i32) -> Result<Option<&'static str>, SystemError> {
    #[allow(non_upper_case_globals)] // názvy konštánt určila knižnica
    match status {
        NetSetupDomainName => Ok(Some(IN_DOMAIN)),
        NetSetupWorkgroupName | NetSetupUnjoined => {
            Ok(in_organization()?.then_some(IN_ORGANIZATION))
        }
        _ => Err(SystemError::Other(
            "Windows neprezradil, či počítač patrí do domény".to_owned(),
        )),
    }
}

/// Do čoho je počítač zaradený a ako sa to volá.
fn join_information() -> Result<(i32, String), SystemError> {
    let mut name: PWSTR = ptr::null_mut();
    let mut status = NetSetupUnknownStatus;
    // SAFETY: nulový server je tento počítač, `name` a `status` sú miesta na výsledok.
    check(unsafe { NetGetJoinInformation(ptr::null(), &mut name, &mut status) })?;
    if name.is_null() {
        return Ok((status, String::new()));
    }
    // SAFETY: po úspechu je `name` text ukončený nulou.
    let text = unsafe { copy_text(name) };
    // SAFETY: text pridelila predošlá funkcia a uvoľňuje sa raz.
    unsafe { NetApiBufferFree(name.cast()) };
    Ok((status, text.to_string_lossy().into_owned()))
}

/// Či celý počítač patrí organizácii. Pracovné konto pridané na vlastnom počítači ním nie je.
fn in_organization() -> Result<bool, SystemError> {
    let mut info = ptr::null_mut();
    // SAFETY: nulové označenie organizácie znamená ktorúkoľvek, `info` je miesto na výsledok.
    let result = unsafe { NetGetAadJoinInformation(ptr::null(), &mut info) };
    if result < 0 {
        return Err(error(result.cast_unsigned()));
    }
    // SAFETY: ukazovateľ je nulový, keď počítač nikam nepatrí, inak ukazuje na údaje, ktoré
    // vyplnil Windows a ešte sa neuvoľnili.
    let kind = unsafe { info.as_ref() }.map(|info| info.joinType);
    if kind.is_some() {
        // SAFETY: údaje pridelila predošlá funkcia a uvoľňujú sa raz.
        unsafe { NetFreeAadJoinInformation(info) };
    }
    Ok(kind == Some(DSREG_DEVICE_JOIN))
}

pub(crate) fn computer_name(kind: COMPUTER_NAME_FORMAT) -> Result<String, SystemError> {
    let mut name = [0; 256];
    let mut size = name.len() as u32;
    // SAFETY: `name` je miesto na výsledok a `size` jeho skutočná dĺžka.
    check_bool(unsafe { GetComputerNameExW(kind, name.as_mut_ptr(), &mut size) })?;
    // po úspechu `size` ukončovaciu nulu nepočíta
    let name = name.get(..size as usize).unwrap_or_default();
    Ok(String::from_utf16_lossy(name))
}
