//! Odobratie a vrátenie aplikácií a záznam o nich.
//!
//! Záznam je zoznam, nie poradie behov ako pri nastaveniach: aplikácia, ktorá sa vrátiť nedá, nesmie
//! zakryť ostatné ani zablokovať „Vrátiť zmeny“. Leží v priečinku konta, preto sa mu neverí. Vrátiť sa
//! podľa neho dá iba aplikácia zo zabudovaného zoznamu.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::App;
use crate::record::replace;

/// Názov súboru v priečinku ZORY. Záznamy behov majú v názve iba číslo, takže sa nepomýlia.
const FILE: &str = "aplikacie.json";
const FORMAT: u32 = 1;
/// Najväčší súbor; skutočný má niekoľko riadkov.
const MAX_FILE: u64 = 64 * 1024;

/// Balíky aplikácií prihláseného konta. Chyba je dôvod pre človeka.
pub trait Packages {
    /// Celé meno balíka, ktorý z tejto rodiny konto má; `None`, keď žiadny.
    fn find(&self, family: &str) -> Result<Option<String>, String>;

    /// Či balík ostane v počítači aj bez tohto konta: má ho iné konto alebo čaká na nové.
    fn stays(&self, family: &str) -> Result<bool, String>;

    /// Či aplikácia práve beží.
    fn is_running(&self, family: &str) -> Result<bool, String>;

    /// Odoberie balík tomuto kontu, iným nie.
    fn remove(&self, package: &str) -> Result<(), String>;

    /// Vráti kontu balík, ktorý v počítači ostal.
    fn register(&self, family: &str) -> Result<(), String>;
}

/// Ako dopadlo odobratie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// Konto ju už nemá.
    Removed {
        /// Či jej súbory ostali v počítači; `None`, keď sa to zistiť nedá.
        stays: Option<bool>,
    },
    /// Konto ju nemalo.
    Missing,
    /// Práve beží a ZORA ju násilím nezatvára.
    Running,
    /// Nepodarilo sa.
    Failed(String),
}

/// Ako dopadlo alebo by dopadlo vrátenie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Return {
    /// Konto ju znova má.
    Returned,
    /// Konto ju už malo.
    Present,
    /// V počítači už nie je, vrátiť ju vie iba Obchod.
    Gone,
    /// V zozname tejto ZORY nie je.
    Unknown,
    /// Nepodarilo sa, dá sa to skúsiť znova.
    Failed(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u32,
    removed: Vec<String>,
}

/// Záznam o tom, ktoré aplikácie ZORA kontu odobrala.
#[derive(Debug, Clone)]
pub struct Removed(PathBuf);

impl Removed {
    /// Záznam v priečinku ZORY v profile konta.
    pub fn new(data: &Path) -> Self {
        Self(data.join(FILE))
    }

    /// Rodinné mená v poradí, v akom ich ZORA odobrala.
    pub fn families(&self) -> Result<Vec<String>, String> {
        let unreadable = |reason: String| {
            format!(
                "záznam o odobratých aplikáciách {} sa nedá prečítať: {reason}",
                self.0.display()
            )
        };
        let file = match File::open(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            file => file.map_err(|error| unreadable(error.to_string()))?,
        };
        let mut text = String::new();
        let read = file.take(MAX_FILE + 1).read_to_string(&mut text);
        read.map_err(|error| unreadable(error.to_string()))?;
        if text.len() as u64 > MAX_FILE {
            return Err(unreadable("je priveľký".to_owned()));
        }
        let record: Record =
            serde_json::from_str(&text).map_err(|error| unreadable(error.to_string()))?;
        if record.format != FORMAT {
            return Err(unreadable(format!("neznáma verzia {}", record.format)));
        }
        Ok(record.removed)
    }

    /// Pridá aplikáciu do záznamu alebo ju z neho vyradí. Prázdny záznam sa zmaže.
    fn note(&self, family: &str, removed: bool) -> Result<(), String> {
        let mut families = self.families()?;
        families.retain(|other| other != family);
        if removed {
            families.push(family.to_owned());
        }
        let done = if families.is_empty() {
            match fs::remove_file(&self.0) {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                done => done,
            }
        } else {
            let record = Record {
                format: FORMAT,
                removed: families,
            };
            let text = serde_json::to_string_pretty(&record).map_err(|error| error.to_string())?;
            replace(&self.0, &text)
        };
        done.map_err(|error| {
            let path = self.0.display();
            format!("záznam o odobratých aplikáciách {path} sa nedá uložiť: {error}")
        })
    }
}

/// Odoberie aplikáciu prihlásenému kontu. Bez uloženého záznamu sa nezmení nič; či sa to podarilo,
/// rozhodne nový pohľad do zoznamu, nie odpoveď Windows.
pub fn remove(app: &App, packages: &dyn Packages, removed: &Removed) -> Removal {
    let family = app.family.as_str();
    let work = || {
        let Some(package) = packages.find(family)? else {
            return Ok(Removal::Missing);
        };
        if packages.is_running(family)? {
            return Ok(Removal::Running);
        }
        removed.note(family, true)?;
        let done = packages.remove(&package);
        if packages.find(family)?.is_none() {
            let stays = packages.stays(family).ok();
            return Ok(Removal::Removed { stays });
        }
        removed.note(family, false)?;
        done?;
        Err("Windows chybu neohlásil, ale aplikácia v konte ostala".to_owned())
    };
    work().unwrap_or_else(Removal::Failed)
}

/// Vráti kontu aplikáciu, ktorú mu ZORA odobrala. Čo je vybavené, zo záznamu zmizne.
pub fn restore(family: &str, list: &[App], packages: &dyn Packages, removed: &Removed) -> Return {
    let work = || {
        let outcome = match outlook(family, list, packages) {
            Return::Returned | Return::Gone => {
                let done = packages.register(family);
                if packages.find(family)?.is_some() {
                    Return::Returned
                } else if packages.stays(family) == Ok(false) {
                    Return::Gone
                } else {
                    done?;
                    return Err(
                        "Windows chybu neohlásil, ale aplikácia sa v konte neukázala".into(),
                    );
                }
            }
            Return::Present => Return::Present,
            other => return Ok(other),
        };
        removed.note(family, false)?;
        Ok(outcome)
    };
    work().unwrap_or_else(Return::Failed)
}

/// Čo by [`restore`] urobilo. Iba číta.
pub fn outlook(family: &str, list: &[App], packages: &dyn Packages) -> Return {
    if list.iter().all(|app| app.family != family) {
        return Return::Unknown;
    }
    match packages.find(family) {
        Err(reason) => Return::Failed(reason),
        Ok(Some(_)) => Return::Present,
        // Keď sa to zistiť nedá, ukáže to až pokus.
        Ok(None) if packages.stays(family) == Ok(false) => Return::Gone,
        Ok(None) => Return::Returned,
    }
}
