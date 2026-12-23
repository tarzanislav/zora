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

    /// Či balík tejto rodiny čaká na nové kontá. Jeho súbory potom v počítači ostanú.
    fn is_prepared(&self, family: &str) -> Result<bool, String>;

    /// Či sú súbory balíka s týmto celým menom v počítači, aj keď ho toto konto nemá.
    fn is_staged(&self, package: &str) -> Result<bool, String>;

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
        /// Či jej súbory v počítači ostanú; `None`, keď to závisí od iných kont alebo sa to zistiť nedá.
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

/// Odobratá aplikácia v zázname.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Rodinné meno, podľa neho sa aplikácia vráti.
    pub family: String,
    /// Celé meno balíka, ktorý konto malo. Slúži iba na otázku, či je ešte v počítači.
    pub package: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u32,
    removed: Vec<Item>,
}

/// Záznam o tom, ktoré aplikácie ZORA kontu odobrala.
#[derive(Debug, Clone)]
pub struct Removed(PathBuf);

impl Removed {
    /// Záznam v priečinku ZORY v profile konta.
    pub fn new(data: &Path) -> Self {
        Self(data.join(FILE))
    }

    /// Aplikácie v poradí, v akom ich ZORA odobrala.
    pub fn items(&self) -> Result<Vec<Item>, String> {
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

    /// Zapíše, že konto malo tento balík, alebo s `None` aplikáciu zo záznamu vyradí. Prázdny záznam sa
    /// zmaže.
    fn note(&self, family: &str, package: Option<String>) -> Result<(), String> {
        let mut items = self.items()?;
        items.retain(|item| item.family != family);
        items.extend(package.map(|package| Item {
            family: family.to_owned(),
            package,
        }));
        let done = if items.is_empty() {
            match fs::remove_file(&self.0) {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                done => done,
            }
        } else {
            let record = Record {
                format: FORMAT,
                removed: items,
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
        removed.note(family, Some(package.clone()))?;
        let done = packages.remove(&package);
        if packages.find(family)?.is_none() {
            let stays = match (packages.is_prepared(family), packages.is_staged(&package)) {
                (Ok(true), _) => Some(true),
                (Ok(false), Ok(false)) => Some(false),
                _ => None,
            };
            return Ok(Removal::Removed { stays });
        }
        removed.note(family, None)?;
        done?;
        Err("Windows chybu neohlásil, ale aplikácia v konte ostala".to_owned())
    };
    work().unwrap_or_else(Removal::Failed)
}

/// Vráti kontu aplikáciu, ktorú mu ZORA odobrala. Čo je vybavené, zo záznamu zmizne.
pub fn restore(item: &Item, list: &[App], packages: &dyn Packages, removed: &Removed) -> Return {
    let family = item.family.as_str();
    let work = || {
        let outcome = match outlook(item, list, packages) {
            // Aj zdanlivo stratená sa skúsi vrátiť: iné konto mohlo dostať jej novšiu verziu.
            expected @ (Return::Returned | Return::Gone) => {
                let done = packages.register(family);
                if packages.find(family)?.is_some() {
                    Return::Returned
                } else if expected == Return::Gone {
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
        removed.note(family, None)?;
        Ok(outcome)
    };
    work().unwrap_or_else(Return::Failed)
}

/// Čo by [`restore`] urobilo. Iba číta.
pub fn outlook(item: &Item, list: &[App], packages: &dyn Packages) -> Return {
    let Item { family, package } = item;
    if list.iter().all(|app| app.family != *family) {
        return Return::Unknown;
    }
    // Keď sa to zistiť nedá, ukáže to až pokus.
    let gone =
        || packages.is_prepared(family) == Ok(false) && packages.is_staged(package) == Ok(false);
    match packages.find(family) {
        Err(reason) => Return::Failed(reason),
        Ok(Some(_)) => Return::Present,
        Ok(None) if gone() => Return::Gone,
        Ok(None) => Return::Returned,
    }
}
