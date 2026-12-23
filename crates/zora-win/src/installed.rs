//! Zoznam nainštalovaných programov v registri. Iba číta.

use windows_sys::Win32::System::Registry::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::programs::{Entry, Found, Identity};
use zora_core::system::SystemError;

use crate::registry::{Key, decode};

const COMPUTER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
/// Zoznam 32-bitových programov, ako ho vidí 64-bitový program.
const COMPUTER_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const ACCOUNT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// Najdlhšia hodnota, ktorá sa číta. Dlhšia sa berie, akoby nebola.
const MAX_VALUE: u32 = 8 * 1024;

fn list(wow64: bool) -> &'static str {
    if wow64 { COMPUTER_32 } else { COMPUTER }
}

/// Nájde program medzi nainštalovanými pre celý počítač a s `account` aj pre konto, pod ktorým
/// program beží. Skrytá časť konto nečíta: môže byť iné a zapisuje doň hocikto.
pub fn find(identity: &Identity, account: bool) -> Result<Option<Found>, SystemError> {
    for wow64 in [false, true] {
        let entry = |key| Some(Entry { key, wow64 });
        if let Some(found) = search(Hive::LocalMachine, list(wow64), identity, entry)? {
            return Ok(Some(found));
        }
    }
    if account {
        return search(Hive::CurrentUser, ACCOUNT, identity, |_| None);
    }
    Ok(None)
}

/// Prečíta jeden kľúč zoznamu pre celý počítač.
pub fn entry(entry: &Entry) -> Result<Option<Found>, SystemError> {
    if entry.key.contains('\\') {
        return Err(SystemError::UnexpectedType);
    }
    let path = format!(r"{}\{}", list(entry.wow64), entry.key);
    let key = Key::open(Hive::LocalMachine, &path, KEY_QUERY_VALUE)?;
    Ok(key.map(|key| read(&key, Some(entry.clone()))))
}

fn search(
    hive: Hive,
    path: &str,
    identity: &Identity,
    entry: impl Fn(String) -> Option<Entry>,
) -> Result<Option<Found>, SystemError> {
    let Some(all) = Key::open(hive, path, KEY_ENUMERATE_SUB_KEYS)? else {
        return Ok(None);
    };
    for name in all.names()? {
        // Kľúč medzitým mohol zmiznúť.
        let Ok(Some(key)) = Key::open(hive, &format!(r"{path}\{name}"), KEY_QUERY_VALUE) else {
            continue;
        };
        if identity.matches(&name, text(&key, "DisplayName").as_deref()) {
            return Ok(Some(read(&key, entry(name))));
        }
    }
    Ok(None)
}

fn read(key: &Key, entry: Option<Entry>) -> Found {
    let msi = key.get("WindowsInstaller", 4).ok().flatten();
    let msi = msi.and_then(|(kind, bytes)| decode(kind, &bytes));
    Found {
        entry,
        version: text(key, "DisplayVersion"),
        uninstall: text(key, "UninstallString"),
        location: text(key, "InstallLocation"),
        msi: msi == Some(RegistryData::Dword(1)),
    }
}

fn text(key: &Key, value: &str) -> Option<String> {
    let (kind, bytes) = key.get(value, MAX_VALUE).ok()??;
    match decode(kind, &bytes)? {
        RegistryData::String(text) | RegistryData::ExpandString(text) => Some(text),
        _ => None,
    }
}
