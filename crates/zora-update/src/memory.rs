//! Čo si ZORA o nových verziách pamätá pre konto: súbor `nova-verzia.json` v jej priečinku.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zora_core::record::replace;
use zora_core::release::Version;

const FILE: &str = "nova-verzia.json";
const MAX_FILE: u64 = 4 * 1024;

/// Dni sú počty dní od roku 1970. Neznáme pole neprekáža, mohla ho pridať novšia ZORA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// Či sa smie zisťovať sama.
    #[serde(rename = "zistovat")]
    pub on: bool,
    /// Kedy sa ZORA naposledy pripojila, aj neúspešne.
    #[serde(rename = "pokus")]
    pub tried: Option<u32>,
    /// Kedy naposledy dostala platný zoznam.
    #[serde(rename = "overene")]
    pub checked: Option<u32>,
    /// Najvyššia verzia v platnom zozname. So starším ju už nikto neoklame.
    #[serde(rename = "najvyssia")]
    pub seen: Option<Version>,
    /// Verzia, ktorú si človek odložil.
    #[serde(rename = "odlozena")]
    pub skipped: Option<Version>,
}

impl Memory {
    const NEW: Self = Self {
        on: true,
        tried: None,
        checked: None,
        seen: None,
        skipped: None,
    };

    /// Prečíta pamäť konta. Poškodená sa správa ako vypnutá: ZORA sa radšej nepripojí, než by
    /// prehliadla, že to človek zakázal.
    pub fn read(data: &Path) -> Self {
        let mut text = String::new();
        let read = File::open(data.join(FILE))
            .and_then(|file| file.take(MAX_FILE).read_to_string(&mut text));
        let known = match read {
            Err(error) if error.kind() == ErrorKind::NotFound => return Self::NEW,
            Err(_) => None,
            Ok(_) => serde_json::from_str(&text).ok(),
        };
        known.unwrap_or(Self {
            on: false,
            ..Self::NEW
        })
    }

    /// Zmení pamäť na disku a vráti novú. Číta ju zakaždým znova, medzitým ju mohlo zmeniť iné okno.
    pub fn change(data: &Path, act: impl FnOnce(&mut Self)) -> Result<Self, String> {
        let mut memory = Self::read(data);
        act(&mut memory);
        let text = serde_json::to_string_pretty(&memory).map_err(|error| error.to_string())?;
        fs::create_dir_all(data)
            .and_then(|()| replace(&data.join(FILE), &(text + "\n")))
            .map_err(|error| format!("údaj o novej verzii sa nedá zapísať: {error}"))?;
        Ok(memory)
    }
}
