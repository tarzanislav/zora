//! Záznam vrátenia: čo bolo pred zmenou a čo ZORA nastavila.
//!
//! Záznam leží na disku, takže ho mohol niekto zmeniť. Jeho čítanie je preto prísne a pri vrátení
//! sa každá položka ešte porovná so zabudovaným katalógom, pozri [`crate::revert`].

use serde::{Deserialize, Serialize};

use crate::state::{Place, State};

/// Podporovaná verzia formátu záznamu.
pub const FORMAT: u32 = 1;

/// Celý záznam.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// Verzia formátu, pozri [`FORMAT`].
    format: u32,
    /// Vykonané voľby v poradí, v akom sa menili.
    pub entries: Vec<Entry>,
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
            entries: Vec::new(),
        }
    }
}

impl Record {
    /// Prečíta záznam. Neznáme alebo chýbajúce pole, nesprávny typ aj iná verzia sú chyba.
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
}
