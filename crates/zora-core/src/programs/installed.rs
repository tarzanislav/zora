//! Čo už v počítači je: rozpoznanie programu v zozname nainštalovaných, porovnanie verzií a záznam
//! o programe, ktorý pridala ZORA.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::Program;
use crate::catalog::is_guid;
use crate::state::required;

/// Podporovaná verzia záznamu.
const RECORD: u32 = 1;

/// Ako program spoznať medzi nainštalovanými.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// Názov kľúča v zozname, ak je pri všetkých verziách rovnaký. Pri balíku MSI je to kód presne
    /// tejto verzie.
    #[serde(deserialize_with = "required")]
    pub key: Option<String>,
    /// Kód, ktorý majú spoločný všetky verzie balíka MSI (`UpgradeCode`). Iné programy ho nemajú.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_code: Option<String>,
    /// Zobrazovaný názov bez verzie. Môže za ním nasledovať iba číslo verzie alebo zátvorka.
    pub name: String,
}

/// Kľúč v zozname nainštalovaných programov pre celý počítač.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Názov kľúča.
    pub key: String,
    /// Či je v zozname 32-bitových programov.
    pub wow64: bool,
}

/// Program nájdený medzi nainštalovanými.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Kde v zozname je. `None`, keď je nainštalovaný iba pre jedno konto.
    pub entry: Option<Entry>,
    /// Zobrazovaná verzia.
    pub version: Option<String>,
    /// Príkaz na odinštalovanie, ako ho zapísal inštalátor.
    pub uninstall: Option<String>,
    /// Kde program leží, ak to inštalátor zapísal.
    pub location: Option<String>,
    /// Či ho inštalovala služba Windows Installer.
    pub msi: bool,
}

/// Čo to pre inštaláciu znamená.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// V počítači nie je.
    Missing,
    /// Je v rovnakej verzii.
    Same,
    /// Je v novšej verzii.
    Newer,
    /// Je v staršej verzii. ZORA ju neprepisuje.
    Older,
    /// Je, ale verzie sa porovnať nedajú.
    Unclear,
}

/// Záznam o programe, ktorý pridala ZORA. Leží tam, kam zapisujú iba správcovia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Added {
    format: u32,
    /// Názov.
    pub name: String,
    /// Verzia, ktorú ZORA inštalovala.
    pub version: String,
    /// Cieľový priečinok v `Program Files`.
    pub folder: String,
    /// Parametre tichého odinštalovania; pri MSI chýbajú.
    #[serde(deserialize_with = "required")]
    pub uninstall: Option<String>,
    /// Ako ho spoznať. Novšia ZORA ho v zozname už mať nemusí.
    pub installed: Identity,
    /// Kde v zozname nainštalovaných je. `None` znamená, že sa inštalácia iba začala.
    #[serde(deserialize_with = "required")]
    pub entry: Option<Entry>,
}

impl Identity {
    /// Či kľúč s týmto názvom patrí programu. Podobne nazvaný program (`7-Zip ZS`) to nie je.
    pub fn matches(&self, key: &str, name: Option<&str>) -> bool {
        let rest = name.and_then(|name| name.strip_prefix(self.name.as_str()));
        let same_name = rest.is_some_and(|rest| {
            let next = rest.strip_prefix(' ').and_then(|rest| rest.chars().next());
            rest.is_empty() || next.is_some_and(|c| c.is_ascii_digit() || c == '(')
        });
        self.is_key(key) || same_name
    }

    /// Či je to presne kľúč zo zoznamu programov.
    pub fn is_key(&self, key: &str) -> bool {
        let own = self.key.as_deref();
        own.is_some_and(|own| own.eq_ignore_ascii_case(key))
    }
}

/// Čísla verzie bez núl na konci: `26.1` a `26.1.0` je to isté.
pub(super) fn numbers(version: &str) -> Option<Vec<u32>> {
    let numbers: Option<Vec<u32>> = version
        .split('.')
        .map(|part| {
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse().ok())?
        })
        .collect();
    let mut numbers = numbers?;
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    Some(numbers)
}

impl Program {
    /// Porovná nájdený program so zoznamom.
    pub fn presence(&self, found: Option<&Found>) -> Presence {
        found.map_or(Presence::Missing, |found| {
            self.compare(found.version.as_deref())
        })
    }

    /// Porovná verziu programu, ktorý v počítači už je.
    pub fn compare(&self, version: Option<&str>) -> Presence {
        let there = version.and_then(numbers);
        match there.zip(numbers(&self.version)).map(|(a, b)| a.cmp(&b)) {
            Some(Ordering::Equal) => Presence::Same,
            // Bez pevnej verzie je v zozname iba tá najnižšia.
            Some(Ordering::Greater) if self.latest.is_some() => Presence::Same,
            Some(Ordering::Greater) => Presence::Newer,
            Some(Ordering::Less) => Presence::Older,
            None => Presence::Unclear,
        }
    }

    /// Povie, čo v počítači už je a prečo to ZORA nechá tak.
    pub fn describe_present(&self, version: Option<&str>) -> String {
        let version = version.unwrap_or("bez čísla");
        match self.compare(Some(version)) {
            Presence::Missing | Presence::Same => format!("v počítači je verzia {version}"),
            Presence::Newer => format!("v počítači je novšia verzia {version}"),
            Presence::Unclear => {
                format!("v počítači je verzia {version}, porovnať sa nedá; ZORA ju nechá tak")
            }
            Presence::Older if self.updates_itself => format!(
                "v počítači je verzia {version}, ZORA pozná {}; program sa aktualizuje sám, ZORA ho \
                 neprepisuje",
                self.version
            ),
            Presence::Older => format!(
                "v počítači je verzia {version}, ZORA pozná {}; ZORA ju neprepisuje, novšiu nájdeš na \
                 stránke programu",
                self.version
            ),
        }
    }

    /// Záznam, ktorý sa zapíše pred inštaláciou (`entry` chýba) a po nej.
    pub fn added(&self, entry: Option<Entry>) -> Added {
        Added {
            format: RECORD,
            name: self.name.clone(),
            version: self.version.clone(),
            folder: self.folder.clone(),
            uninstall: self.uninstall.clone(),
            installed: self.installed.clone(),
            entry,
        }
    }
}

impl Added {
    /// Prečíta záznam. Neznáme pole, nesprávny typ aj iná verzia sú chyba.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let unreadable = |error: &dyn ToString| format!("záznam o programe: {}", error.to_string());
        let added: Self = serde_json::from_str(text).map_err(|error| unreadable(&error))?;
        if added.format != RECORD {
            return Err(unreadable(&format!("neznáma verzia {}", added.format)));
        }
        Ok(added)
    }

    /// Zapíše záznam ako JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }
}

impl Found {
    /// Či program podľa zápisu v zozname leží v priečinku `folder` niektorého z koreňov `roots`.
    pub fn is_in(&self, roots: &[String], folder: &str) -> bool {
        let command = self.uninstall.as_deref().unwrap_or_default();
        let location = self.location.as_deref().map(|path| path.trim_matches('"'));
        let location = location.and_then(|path| inside(path.trim_end_matches('\\'), roots, folder));
        location.is_some() || uninstaller(command, roots, folder).is_some()
    }

    /// Kód balíka MSI bez zátvoriek, ak ho inštalovala služba Windows Installer.
    pub fn msi_code(&self) -> Option<&str> {
        package_code(&self.entry.as_ref().filter(|_| self.msi)?.key)
    }
}

/// Kód `{…}` z kľúča balíka MSI, bez zátvoriek.
pub(super) fn package_code(key: &str) -> Option<&str> {
    let code = key.strip_prefix('{')?.strip_suffix('}')?;
    is_guid(&code.to_ascii_lowercase()).then_some(code)
}

/// Cesta k odinštalátoru z príkazu v zozname nainštalovaných. Prijme sa iba program `.exe`
/// v priečinku `folder` niektorého z koreňov `roots` (`Program Files`), kam bežné konto nezapíše.
/// Parametre z príkazu sa neberú.
pub fn uninstaller(command: &str, roots: &[String], folder: &str) -> Option<String> {
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.0,
        None => {
            // Bez úvodzoviek sa cesta končí prvým „.exe“, za ktorým je medzera alebo koniec.
            let lower = command.to_ascii_lowercase();
            let mut ends = lower
                .match_indices(".exe")
                .map(|(at, part)| at + part.len());
            let end = ends.find(|end| matches!(lower.as_bytes().get(*end), None | Some(b' ')))?;
            command.get(..end)?
        }
    };
    let is_program = path.to_ascii_lowercase().ends_with(".exe");
    let deep = inside(path, roots, folder)? > 1;
    (is_program && deep).then(|| path.to_owned())
}

/// Koľko častí má cesta od priečinka `folder` v niektorom z koreňov, vrátane neho. `None`, keď vedie
/// inam alebo sa dá čítať dvojako.
fn inside(path: &str, roots: &[String], folder: &str) -> Option<usize> {
    let rest = roots.iter().find_map(|root| {
        let start = path.get(..root.len())?;
        let rest = path.get(root.len()..)?.strip_prefix('\\')?;
        start.eq_ignore_ascii_case(root).then_some(rest)
    })?;
    let parts: Vec<&str> = rest.split('\\').collect();
    let clean = |part: &&str| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains(['/', ':', '*', '?', '<', '>', '|', '"'])
            && !part.contains(char::is_control)
    };
    let own = parts[0].eq_ignore_ascii_case(folder);
    (own && parts.iter().all(clean)).then_some(parts.len())
}
