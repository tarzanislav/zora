//! Drobné fakty o počítači, ktoré vysvetľujú, prečo niečo nešlo.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use windows_sys::Win32::System::Registry::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::system::SystemError;

pub use crate::computer::waits_for_restart;
use crate::power;
use crate::registry::{self, Key};

/// Priečinky kont v počítači.
const PROFILES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";
/// Kontrola aplikácií Smart App Control. Kľúč Microsoft neopisuje, preto sa iba číta.
const CONTROL: &str = r"SYSTEM\CurrentControlSet\Control\CI\Policy";
const SESSION: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager";
const RESTORE: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";

fn number(key: &str, value: &str) -> Option<u32> {
    match registry::read(Hive::LocalMachine, key, value) {
        Ok(Some(RegistryData::Dword(number))) => Some(number),
        _ => None,
    }
}

/// Stav kontroly aplikácií, ktorá nepodpísaný program nepustí vôbec.
pub fn smart_app_control() -> &'static str {
    match number(CONTROL, "VerifiedAndReputablePolicyState") {
        Some(0) => "vypnutá",
        Some(1) => "zapnutá",
        Some(2) => "vyhodnocuje sa",
        _ => "nezistená",
    }
}

/// Či Windows chráni nejaký disk, inak bod obnovenia nevznikne.
pub fn is_protected() -> Option<bool> {
    number(RESTORE, "RPSessionInterval").map(|number| number != 0)
}

/// Či niektoré súbory čakajú na výmenu pri reštarte. Ich cesty sa nečítajú.
pub fn has_pending_renames() -> Option<bool> {
    let key = Key::open(Hive::LocalMachine, SESSION, KEY_QUERY_VALUE).ok()??;
    let names = key.value_names().ok()?;
    Some(
        names
            .iter()
            .any(|name| name == "PendingFileRenameOperations"),
    )
}

/// Zóna zo značky, ktorú k súboru stiahnutému z internetu pridá prehliadač; tri je internet. Odkiaľ
/// presne je, sa nečíta. `None`, keď značku nemá.
pub fn zone(file: &Path) -> Option<u32> {
    let mut mark = OsString::from(file);
    mark.push(":Zone.Identifier");
    let mut text = String::new();
    File::open(mark)
        .ok()?
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    let zone = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("ZoneId="));
    zone?.trim().parse().ok()
}

/// Názvy priečinkov kont v počítači. Zvyčajne sú to ich mená, preto do Dohľadu nepatria.
pub fn account_folders() -> Vec<String> {
    let list = || {
        let key = Key::open(Hive::LocalMachine, PROFILES, KEY_ENUMERATE_SUB_KEYS)?;
        key.map_or_else(|| Ok(Vec::new()), |key| key.names())
    };
    let list: Result<Vec<String>, SystemError> = list();
    let folder = |sid: String| {
        // Kontá Windows, napríklad LocalService, ním nie sú.
        if !sid.starts_with("S-1-5-21-") && !sid.starts_with("S-1-12-1-") {
            return None;
        }
        let key = format!(r"{PROFILES}\{sid}");
        match registry::read(Hive::LocalMachine, &key, "ProfileImagePath") {
            Ok(Some(RegistryData::String(path) | RegistryData::ExpandString(path))) => {
                path.rsplit('\\').next().map(ToOwned::to_owned)
            }
            _ => None,
        }
    };
    list.unwrap_or_default()
        .into_iter()
        .filter_map(folder)
        .collect()
}

/// Označenie zapnutého plánu napájania.
pub fn power_plan() -> Option<String> {
    power::active().ok()
}

/// Voľné miesto na disku s Windows v bajtoch.
pub fn windows_disk() -> Option<u64> {
    crate::computer::disk().map(|(_, free)| free)
}
