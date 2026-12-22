//! Záznam vrátenia: čo bolo pred zmenou a čo ZORA nastavila.
//!
//! Záznam leží na disku, takže ho mohol niekto zmeniť. Jeho čítanie je preto prísne a pri vrátení
//! sa každá položka ešte porovná so zabudovaným katalógom, pozri [`crate::revert`].

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state::{Place, State};

/// Podporovaná verzia formátu záznamu.
pub const FORMAT: u32 = 1;

/// Najväčší súbor záznamu. Skutočný má niekoľko KB; väčší ZORA nezapíše ani nenačíta do pamäti.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// Celý záznam.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// Verzia formátu, pozri [`FORMAT`].
    format: u32,
    /// Iba v zázname konta: posledný záznam počítača v čase tohto behu. Chýba, keď žiadny nebol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<ComputerRun>,
    /// Vykonané voľby v poradí, v akom sa menili.
    pub entries: Vec<Entry>,
}

/// Číslo záznamu počítača a jeho vzťah k behu konta. Podľa neho sa pri vrátení pozná poradie behov;
/// hodiny konta a počítača sa neporovnávajú, mohli sa medzitým posunúť.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComputerRun {
    /// Zmeny počítača z toho istého behu.
    Same(u64),
    /// Skorší beh.
    Earlier(u64),
}

/// Jedna vykonaná voľba.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Označenie nastavenia v katalógu.
    pub setting: String,
    /// Zmenené miesta v poradí, v akom sa menili.
    pub changes: Vec<Change>,
}

/// Zmena jedného miesta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// Čo sa mení.
    pub place: Place,
    /// Stav pred zmenou.
    pub original: State,
    /// Stav, ktorý ZORA nastavuje.
    pub applied: State,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            format: FORMAT,
            computer: None,
            entries: Vec::new(),
        }
    }
}

impl Record {
    /// Prečíta záznam. Neznáme alebo chýbajúce povinné pole, nesprávny typ aj iná verzia sú chyba.
    pub fn from_json(text: &str) -> Result<Self, String> {
        /// Verzia sa číta prvá, aby novší záznam ohlásil verziu, a nie neznáme pole.
        #[derive(Deserialize)]
        struct Header {
            format: u32,
        }
        let unreadable = |error| format!("záznam sa nedá prečítať: {error}");
        let header: Header = serde_json::from_str(text).map_err(unreadable)?;
        if header.format != FORMAT {
            return Err(format!(
                "neznáma verzia záznamu {}, čakám {FORMAT}",
                header.format
            ));
        }
        serde_json::from_str(text).map_err(unreadable)
    }

    /// Zapíše záznam ako čitateľný JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|error| format!("záznam sa nedá zapísať: {error}"))
    }

    /// Uloží záznam na disk.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = self.to_json()?;
        if text.len() as u64 > MAX_FILE {
            return Err("záznam je príliš veľký".to_owned());
        }
        replace(path, &text)
            .map_err(|error| format!("záznam sa nedá uložiť do {}: {error}", path.display()))
    }

    /// Prečíta záznam z otvoreného súboru. Priveľký odmietne skôr, než ho celý načíta.
    pub fn read(file: impl Read) -> Result<Self, String> {
        let mut text = String::new();
        file.take(MAX_FILE + 1)
            .read_to_string(&mut text)
            .map_err(|error| format!("záznam sa nedá prečítať: {error}"))?;
        if text.len() as u64 > MAX_FILE {
            return Err("súbor je na záznam priveľký".to_owned());
        }
        Self::from_json(&text)
    }
}

/// Zapíše text do susedného súboru `.tmp`, ktorý až potom nahradí starý súbor. Keby počítač uprostred
/// spadol, na disku je buď celý starý, alebo celý nový. Odkaz na mieste súboru sa nahradí tiež, cez
/// neho sa nezapíše.
pub fn replace(path: &Path, text: &str) -> io::Result<()> {
    let mut temporary = OsString::from(path);
    temporary.push(".tmp");
    let temporary = Path::new(&temporary);
    let write = || {
        // Zvyšok po páde programu sa zmaže a súbor vznikne vždy nový, takže sa nezapíše cez odkaz,
        // ktorý by na jeho miesto niekto nastražil.
        if let Err(error) = fs::remove_file(temporary)
            && error.kind() != ErrorKind::NotFound
        {
            return Err(error);
        }
        let mut file = File::create_new(temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(temporary, path)
    };
    write().inspect_err(|_| {
        // Zvyšok po neúspechu neprekáža, najbližšie uloženie ho odstráni.
        let _ = fs::remove_file(temporary);
    })
}
