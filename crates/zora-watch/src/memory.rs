//! Čo si Dohľad pamätá do ďalšieho spustenia: posledná snímka a po ktorý záznam prečítal denníky udalostí.
//! Po štarte Windows sa nič samo nespustí, čo sa stalo medzitým, dočíta až ďalší Dohľad.
//!
//! Súbor leží v priečinku konta, preto sa mu neverí: má pevný tvar a strop a jeho texty sa pred zápisom
//! čistia znova.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};
use zora_core::comparison::Moment;
use zora_core::record::replace;

use crate::files::read;
use crate::snapshot::{MAX_FACTS, Snapshot};

/// Súbor v priečinku ZORY v profile konta. Príponu nemá, `.json` sú tam záznamy na vrátenie.
pub const FILE: &str = "dohlad-stav";
const FORMAT: u32 = 1;
/// Najväčší súbor; skutočný má okolo dvesto kilobajtov.
const MAX_FILE: usize = 4 * 1024 * 1024;

/// Pamäť Dohľadu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Memory {
    format: u32,
    /// Kedy sa uložila.
    pub at: Moment,
    /// Či sa Dohľad vtedy skončil normálne.
    pub finished: bool,
    /// Posledný prečítaný záznam v každom denníku Windows.
    pub records: BTreeMap<String, u64>,
    /// Stav počítača.
    pub snapshot: Snapshot,
}

impl Memory {
    /// Nová pamäť.
    pub fn new(
        at: Moment,
        finished: bool,
        records: BTreeMap<String, u64>,
        snapshot: Snapshot,
    ) -> Self {
        Self {
            format: FORMAT,
            at,
            finished,
            records,
            snapshot,
        }
    }

    /// Prečíta ju; `None`, keď nie je. Poškodená alebo cudzia je chyba.
    pub fn read(data: &Path) -> Result<Option<Self>, String> {
        let text = match read(&data.join(FILE), MAX_FILE) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            text => text.map_err(|error| error.to_string())?,
        };
        let memory: Self = serde_json::from_str(&text).map_err(|_| "má iný tvar")?;
        let small = memory
            .snapshot
            .0
            .values()
            .all(|facts| facts.len() <= MAX_FACTS);
        if memory.format != FORMAT || !small {
            return Err("má iný tvar".to_owned());
        }
        Ok(Some(memory))
    }

    /// Uloží ju tak, aby po výpadku ostala stará alebo nová, nie polovica.
    pub fn save(&self, data: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|error| error.to_string())?;
        if text.len() > MAX_FILE {
            return Err("snímka je priveľká".to_owned());
        }
        replace(&data.join(FILE), &text).map_err(|error| error.to_string())
    }

    /// Zmaže ju.
    pub fn forget(data: &Path) {
        let _ = fs::remove_file(data.join(FILE));
    }
}
