//! Ďalšie fakty, z ktorých vychádza návrh: opotrebenie batérie, grafika, Wi-Fi, programy po štarte a čas od
//! reštartu. Iba číta a nepotrebuje práva správcu; čo sa zistiť nedá, je `None`.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DRP_DRIVER, CM_DRP_SERVICE, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_sys::Win32::System::Power::{
    BATTERY_SYSTEM_BATTERY, BatteryInformation, GUID_DEVICE_BATTERY,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
};
use windows_sys::Win32::System::Registry::KEY_QUERY_VALUE;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::computer::{name, starts};
use zora_core::system::SystemError;

use crate::computer::{ask, present, property};
use crate::registry::{self, Key};
use crate::security::known_folder;

/// Druhy zariadení, ako ich určil Microsoft.
const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const NETWORK: &str = "{4d36e972-e325-11ce-bfc1-08002be10318}";
const CLASSES: &str = r"SYSTEM\CurrentControlSet\Control\Class";
/// `*IfType` v ovládači karty Wi-Fi.
const WIFI: u32 = 71;

pub(crate) const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
/// Čo si človek vypol v Správcovi úloh alebo v Nastaveniach. Microsoft to neopisuje, iba sa to číta.
pub(crate) const APPROVED: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
/// Ikona Zabezpečenia Windows. Patrí k systému a vypínať sa nemá.
const SECURITY: &str = "SecurityHealth";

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

/// Programy z kľúčov Run a z priečinkov Po spustení okrem tých, ktoré si človek vypol.
pub(crate) fn startup() -> Option<Vec<String>> {
    let mut programs = Vec::new();
    for (hive, key, notes) in [
        (Hive::CurrentUser, RUN, "Run"),
        (Hive::LocalMachine, RUN, "Run"),
        (Hive::LocalMachine, RUN_32, "Run32"),
    ] {
        if let Some(run) = Key::open(hive, key, KEY_QUERY_VALUE).ok()? {
            let names = run.value_names().ok()?;
            programs.extend(enabled(hive, notes, names).ok()?);
        }
    }
    for (hive, folder) in [
        (Hive::CurrentUser, &FOLDERID_Startup),
        (Hive::LocalMachine, &FOLDERID_CommonStartup),
    ] {
        let files = files(&known_folder(folder).ok()?)?;
        let files = enabled(hive, "StartupFolder", files).ok()?;
        let stem = |file: String| {
            Path::new(&file)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        };
        programs.extend(files.into_iter().filter_map(stem));
    }
    let programs = programs.into_iter().filter(|program| program != SECURITY);
    Some(programs.filter_map(|program| name(&program)).collect())
}

fn files(folder: &Path) -> Option<Vec<String>> {
    let files = match fs::read_dir(folder) {
        Ok(files) => files,
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let names = files.map(|file| file.map(|file| file.file_name().to_string_lossy().into_owned()));
    let names: Vec<String> = names.collect::<Result<_, _>>().ok()?;
    // Iba vzhľad priečinka, nie program.
    let names = names
        .into_iter()
        .filter(|name| !name.eq_ignore_ascii_case("desktop.ini"));
    Some(names.collect())
}

/// Vynechá, čo si človek vypol.
fn enabled(hive: Hive, notes: &str, names: Vec<String>) -> Result<Vec<String>, SystemError> {
    let notes = Key::open(hive, &format!(r"{APPROVED}\{notes}"), KEY_QUERY_VALUE)?;
    let mut enabled = Vec::new();
    for name in names {
        let note = match &notes {
            Some(notes) => notes.get(&name, 64)?,
            None => None,
        };
        if starts(note.as_ref().map(|(_, bytes)| bytes.as_slice())) {
            enabled.push(name);
        }
    }
    Ok(enabled)
}
