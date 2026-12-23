//! Ďalšie fakty, z ktorých vychádza návrh: opotrebenie batérie, grafika, Wi-Fi, programy po štarte a čas od
//! reštartu. Iba číta a nepotrebuje práva správcu; čo sa zistiť nedá, je `None`.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DRP_DRIVER, CM_DRP_SERVICE, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_sys::Win32::System::Power::{
    BATTERY_SYSTEM_BATTERY, BatteryInformation, GUID_DEVICE_BATTERY,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use zora_core::catalog::{Hive, RegistryData};
use zora_core::startup::{Source, Verdict};

use crate::computer::{ask, present, property};
use crate::{registry, startup};

/// Druhy zariadení, ako ich určil Microsoft.
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const NETWORK: &str = "{4d36e972-e325-11ce-bfc1-08002be10318}";
const CLASSES: &str = r"SYSTEM\CurrentControlSet\Control\Class";
/// `*IfType` v ovládači karty Wi-Fi.
const WIFI: u32 = 71;

const DAY: u64 = 24 * 60 * 60 * 1000;

pub(crate) fn uptime_days() -> u32 {
    // SAFETY: volanie nemá podmienky.
    let days = unsafe { GetTickCount64() } / DAY;
    u32::try_from(days).unwrap_or(u32::MAX)
}

/// Základný adaptér má v ovládači každý obrazový výstup, ktorý nejaký má.
pub(crate) fn basic_graphics() -> Option<bool> {
    let services = present(Some(DISPLAY))?.into_iter();
    let services: Vec<String> = services
        .filter_map(|device| property(device, CM_DRP_SERVICE))
        .collect();
    let basic = |service: &String| service.eq_ignore_ascii_case("BasicDisplay");
    (!services.is_empty()).then(|| services.iter().all(basic))
}

pub(crate) fn wifi() -> Option<bool> {
    let mut known = true;
    for device in present(Some(NETWORK))? {
        // Karta bez ovládača nemá v registri nič; čo to je, sa nevie.
        let kind = property(device, CM_DRP_DRIVER).and_then(|driver| {
            let key = format!(r"{CLASSES}\{driver}");
            registry::read(Hive::LocalMachine, &key, "*IfType").ok()
        });
        match kind {
            Some(Some(RegistryData::Dword(WIFI))) => return Some(true),
            Some(_) => {}
            None => known = false,
        }
    }
    known.then_some(false)
}

/// Najhoršia z batérií počítača; záložný zdroj sa nepočíta.
pub(crate) fn battery_health() -> Option<u8> {
    let paths = batteries()?;
    paths.iter().filter_map(|path| health(path)).min()
}

fn batteries() -> Option<Vec<OsString>> {
    let (class, flags) = (&GUID_DEVICE_BATTERY, CM_GET_DEVICE_INTERFACE_LIST_PRESENT);
    let mut size = 0;
    // SAFETY: `size` je miesto na výsledok a `class` volanie prežije; označenie zariadenia smie byť
    // nulové, potom sa hľadajú všetky.
    let code = unsafe { CM_Get_Device_Interface_List_SizeW(&mut size, class, ptr::null(), flags) };
    if code != CR_SUCCESS {
        return None;
    }
    let mut paths = vec![0; size as usize];
    // SAFETY: `paths` je miesto na výsledok a jeho dĺžka je skutočná; ostatné ako vyššie.
    let code = unsafe {
        CM_Get_Device_Interface_ListW(class, ptr::null(), paths.as_mut_ptr(), size, flags)
    };
    let paths = paths
        .split(|unit| *unit == 0)
        .filter(|path| !path.is_empty());
    (code == CR_SUCCESS).then(|| paths.map(OsString::from_wide).collect())
}

fn health(path: &OsStr) -> Option<u8> {
    let battery = File::open(path).ok()?;
    let mut tag = [0];
    // Otázka je, ako dlho čakať, kým batériu niekto vloží: vôbec.
    ask(&battery, IOCTL_BATTERY_QUERY_TAG, &[0], &mut tag)?;
    let [tag] = tag;
    // BATTERY_QUERY_INFORMATION: ktorá batéria, čo o nej a odhad pri záťaži, ten sa nepýta.
    let question = [tag, BatteryInformation.cast_unsigned(), 0];
    // BATTERY_INFORMATION: vlastnosti, druh, chémia, pôvodná a dnešná plná kapacita a ďalšie štyri.
    let mut answer = [0; 9];
    let code = IOCTL_BATTERY_QUERY_INFORMATION;
    let size = ask(&battery, code, &question, &mut answer)?;
    let [capabilities, _, _, original, today, ..] = answer;
    (tag != 0 && size == size_of_val(&answer) && capabilities & BATTERY_SYSTEM_BATTERY != 0)
        .then(|| zora_core::computer::battery_health(original, today))
        .flatten()
}

/// Programy, ktoré sa po prihlásení naozaj spúšťajú, a z nich tie, ktoré ZORA navrhuje vypnúť.
/// Zabezpečenie Windows a iná ochrana sa neráta, patrí k počítaču.
pub(crate) fn startup() -> (Option<Vec<String>>, Vec<String>) {
    let found = Source::ALL.map(|source| startup::look(source, true));
    let found: Result<Vec<_>, _> = found.into_iter().collect();
    let Ok(found) = found else {
        return (None, Vec::new());
    };
    let programs = found.into_iter().flat_map(|found| found.programs);
    let programs = programs.map(|program| (program.on, program.verdict().0, program.name()));
    let programs: Vec<_> = programs
        .filter(|(on, verdict, _)| *on && *verdict != Verdict::Guarded)
        .collect();
    let named = |wanted: fn(Verdict) -> bool| {
        let own = programs.iter().filter(|(_, verdict, _)| wanted(*verdict));
        own.map(|(.., name)| name.clone()).collect()
    };
    (Some(named(|_| true)), named(|own| own == Verdict::Disable))
}
