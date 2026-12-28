//! Prehľad hodnôt v registri bez ich obsahu.

use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ,
    REG_QWORD, REG_SZ, RegEnumValueW,
};
use zora_core::catalog::Hive;
use zora_core::hidden::trace;
use zora_core::system::SystemError;

use crate::error::error;
use crate::registry::Key;

/// Najdlhší údaj, z ktorého sa počíta odtlačok. Dlhší sa spozná iba podľa dĺžky.
const MAX_DATA: usize = 64 * 1024;
/// Najväčšia hĺbka pod hľadaným kľúčom.
const MAX_DEPTH: usize = 12;

/// Hodnota registra bez obsahu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// Kľúč pod tým, od ktorého sa hľadalo; prázdny je on sám.
    pub key: String,
    /// Názov hodnoty.
    pub name: String,
    /// Druh údaja, ako ho volá Windows.
    pub kind: &'static str,
    /// Dĺžka údaja v bajtoch.
    pub size: u32,
    /// Odtlačok údaja, z ktorého sa pozná iba to, že sa zmenil.
    pub trace: u32,
}

/// Hodnoty kľúča a všetkých kľúčov pod ním, najviac `max`. Druhý výsledok hovorí, či sú to všetky.
/// Chýbajúci kľúč nemá nič; kľúč pod ním, ktorý konto čítať nesmie, sa vynechá.
pub fn values(hive: Hive, root: &str, max: usize) -> Result<(Vec<About>, bool), SystemError> {
    let mut found = Vec::new();
    let mut waiting = vec![(String::new(), 0)];
    while let Some((key, depth)) = waiting.pop() {
        let access = KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS;
        let open = match Key::open(hive, &join(root, &key), access) {
            Ok(Some(open)) => open,
            Err(error) if key.is_empty() => return Err(error),
            _ => continue,
        };
        open.each_value(|name, kind, size, data| {
            found.push(About {
                key: key.clone(),
                name,
                kind: word(kind),
                size,
                trace: data.map_or(0, trace),
            });
        })?;
        if found.len() > max {
            found.truncate(max);
            return Ok((found, false));
        }
        if depth < MAX_DEPTH {
            let inside = open.names()?.into_iter();
            waiting.extend(inside.map(|name| (join(&key, &name), depth + 1)));
        }
    }
    Ok((found, true))
}

fn join(key: &str, name: &str) -> String {
    match (key, name) {
        ("", name) => name.to_owned(),
        (key, "") => key.to_owned(),
        _ => format!(r"{key}\{name}"),
    }
}

fn word(kind: u32) -> &'static str {
    match kind {
        REG_SZ => "REG_SZ",
        REG_EXPAND_SZ => "REG_EXPAND_SZ",
        REG_MULTI_SZ => "REG_MULTI_SZ",
        REG_DWORD => "REG_DWORD",
        REG_QWORD => "REG_QWORD",
        REG_BINARY => "REG_BINARY",
        _ => "iný druh",
    }
}

/// Názvy kľúčov pod týmto; chýbajúci kľúč žiadne nemá.
pub fn subkeys(hive: Hive, key: &str) -> Result<Vec<String>, SystemError> {
    let open = Key::open(hive, key, KEY_ENUMERATE_SUB_KEYS)?;
    open.map_or_else(|| Ok(Vec::new()), |open| open.names())
}

impl Key {
    /// Prejde hodnoty kľúča: názov, druh, dĺžka a údaj, ak nie je pridlhý.
    fn each_value(
        &self,
        mut visit: impl FnMut(String, u32, u32, Option<&[u8]>),
    ) -> Result<(), SystemError> {
        // Názov hodnoty má najviac 16 383 znakov.
        let mut name = vec![0; 16 * 1024];
        let mut data = vec![0_u8; MAX_DATA];
        for index in 0.. {
            let mut length = name.len() as u32;
            let mut size = data.len() as u32;
            let mut kind = 0;
            // SAFETY: kľúč je otvorený, `name` a `data` sú miesta na výsledok a `length` a `size` ich
            // skutočné dĺžky; `kind` je miesto na druh údaja.
            let code = unsafe {
                RegEnumValueW(
                    self.raw(),
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut size,
                )
            };
            let data = match code {
                ERROR_NO_MORE_ITEMS => break,
                ERROR_SUCCESS => data.get(..size as usize),
                // Do `size` dal Windows skutočnú dĺžku.
                ERROR_MORE_DATA => None,
                code => return Err(error(code)),
            };
            let name = name.get(..length as usize).unwrap_or_default();
            visit(String::from_utf16_lossy(name), kind, size, data);
        }
        Ok(())
    }
}
