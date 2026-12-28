//! Zoznam nainštalovaných programov v registri. Iba číta.

use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, ERROR_UNKNOWN_PRODUCT};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MSIINSTALLCONTEXT_USERUNMANAGED, MsiEnumProductsExW, MsiEnumRelatedProductsW,
};
use windows_sys::Win32::System::Registry::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::programs::{Entry, Found, Identity};
use zora_core::system::SystemError;

use crate::error::{check, wide};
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
///
/// Prednosť má kľúč zo zoznamu programov, potom iná verzia toho istého balíka MSI a nakoniec názov.
pub fn find(identity: &Identity, account: bool) -> Result<Option<Found>, SystemError> {
    let mut keys: Vec<String> = identity.key.iter().cloned().collect();
    if let Some(code) = &identity.upgrade_code {
        keys.extend(related(code)?);
    }
    for key in keys {
        for wow64 in [false, true] {
            let key = key.clone();
            if let Some(found) = entry(&Entry { key, wow64 })? {
                return Ok(Some(found));
            }
        }
        if account
            && let Some(key) = Key::open(
                Hive::CurrentUser,
                &format!(r"{ACCOUNT}\{key}"),
                KEY_QUERY_VALUE,
            )?
        {
            return Ok(Some(read(&key, None)));
        }
    }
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

/// Kódy balíkov MSI, ktoré majú spoločný kód `upgrade_code`, teda všetkých verzií toho istého programu.
/// Windows pri tom číta aj zápisy konta, preto sa každý kód ešte hľadá v zozname nainštalovaných.
fn related(upgrade_code: &str) -> Result<Vec<String>, SystemError> {
    let upgrade_code = wide(upgrade_code)?;
    let mut codes = Vec::new();
    // Viac verzií naraz nikto nemá, zápisov v konte by však mohlo byť hocikoľko.
    for index in 0..100 {
        // Kód má 38 znakov a ukončovaciu nulu.
        let mut code = [0; 39];
        // SAFETY: `upgrade_code` je ukončený nulou a `code` je miesto na kód presne v dĺžke, akú
        // funkcia vyžaduje.
        match unsafe { MsiEnumRelatedProductsW(upgrade_code.as_ptr(), 0, index, code.as_mut_ptr()) }
        {
            ERROR_NO_MORE_ITEMS => break,
            result => check(result)?,
        }
        codes.push(String::from_utf16_lossy(&code[..38]));
    }
    Ok(codes)
}

/// Či má konto, pod ktorým program beží, vlastný zápis služby Windows Installer o tomto balíku alebo o inej
/// jeho verzii. Zapísať si ho tam vie hociktorý program konta a Windows Installer by pri inštalácii pre
/// celý počítač otvoril aj úpravu balíka (transformáciu), na ktorú zápis ukazuje.
pub fn is_in_account(identity: &Identity) -> Result<bool, SystemError> {
    let mut codes: Vec<String> = identity.key.iter().cloned().collect();
    if let Some(code) = &identity.upgrade_code {
        codes.extend(related(code)?);
    }
    for code in codes {
        let code = wide(&code)?;
        // SAFETY: `code` je ukončený nulou, nulové konto znamená to dnešné a výsledky netreba, tie
        // ukazovatele smú byť nulové.
        let result = unsafe {
            MsiEnumProductsExW(
                code.as_ptr(),
                ptr::null(),
                MSIINSTALLCONTEXT_USERUNMANAGED.cast_unsigned(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        match result {
            ERROR_SUCCESS => return Ok(true),
            ERROR_NO_MORE_ITEMS | ERROR_UNKNOWN_PRODUCT => {}
            code => check(code)?,
        }
    }
    Ok(false)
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

/// Program v zozname nainštalovaných.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Zoznam a kľúč v ňom.
    pub key: String,
    /// Miesto v zozname pre celý počítač; `None` pri programe iba pre konto.
    pub entry: Option<Entry>,
    /// Názov.
    pub name: String,
    /// Verzia.
    pub version: Option<String>,
}

/// Všetky programy, ktoré majú názov, pre celý počítač aj pre konto, pod ktorým program beží.
pub fn all() -> Result<Vec<Listed>, SystemError> {
    let mut found = Vec::new();
    for (hive, word, path) in [
        (Hive::LocalMachine, "HKLM", COMPUTER),
        (Hive::LocalMachine, "HKLM32", COMPUTER_32),
        (Hive::CurrentUser, "HKCU", ACCOUNT),
    ] {
        let Some(all) = Key::open(hive, path, KEY_ENUMERATE_SUB_KEYS)? else {
            continue;
        };
        for name in all.names()? {
            // Kľúč medzitým mohol zmiznúť.
            let Ok(Some(key)) = Key::open(hive, &format!(r"{path}\{name}"), KEY_QUERY_VALUE) else {
                continue;
            };
            let Some(title) = text(&key, "DisplayName") else {
                continue;
            };
            found.push(Listed {
                key: format!(r"{word}\{name}"),
                entry: (hive == Hive::LocalMachine).then(|| Entry {
                    key: name,
                    wow64: path == COMPUTER_32,
                }),
                name: title,
                version: text(&key, "DisplayVersion"),
            });
        }
    }
    Ok(found)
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
