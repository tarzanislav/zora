//! Zoznam novej verzie (`zora-vydanie.json`): čo sa vydalo a či sa to smie prijať.

use std::fmt;
use std::io::Read;

use serde::Deserialize;

use crate::signed::{Content, Crypto, Digest, Keys, Refusal, open};

/// Názov zoznamu pri vydaní.
pub const LIST: &str = "zora-vydanie.json";

/// Názov súboru s podpismi zoznamu.
pub const SIGNATURES: &str = "zora-vydanie.podpis";

/// Podpísaný opis jedného vydania.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    format: u32,
    #[serde(rename = "druh")]
    kind: String,
    /// Číslo, ktoré medzi zoznamami nikdy neklesá.
    #[serde(rename = "poradie")]
    pub order: u64,
    /// Deň podpisu.
    #[serde(rename = "vydane")]
    pub date: Date,
    /// Vydaná verzia.
    #[serde(rename = "verzia")]
    pub version: Version,
    /// Súbory vydania, najviac jeden pre každý druh procesora.
    #[serde(rename = "subory")]
    pub files: Vec<ReleaseFile>,
}

/// Jeden súbor vydania.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseFile {
    /// Názov bez cesty.
    #[serde(rename = "nazov")]
    pub name: String,
    /// Pre ktorý procesor je.
    #[serde(rename = "architektura")]
    pub architecture: Architecture,
    /// Veľkosť v bajtoch.
    #[serde(rename = "velkost")]
    pub size: u64,
    /// Odtlačok obsahu.
    pub sha256: Digest,
}

/// Druh procesora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Architecture {
    /// Bežné 64-bitové procesory.
    X64,
    /// Procesory ARM.
    Arm64,
}

impl Content for Release {
    const KIND: &'static str = "zora-vydanie";

    fn check(&self) -> Result<(), &'static str> {
        if self.files.is_empty() {
            return Err("nie je v ňom žiadny súbor");
        }
        for (index, file) in self.files.iter().enumerate() {
            if !is_program_name(&file.name) || file.size == 0 {
                return Err("názov alebo veľkosť súboru nie je prípustná");
            }
            let same = |other: &ReleaseFile| {
                other.architecture == file.architecture || other.name == file.name
            };
            if self.files[..index].iter().any(same) {
                return Err("ten istý súbor je v ňom dvakrát");
            }
        }
        Ok(())
    }
}

/// Názov, ktorý nemôže ukázať do iného priečinka: písmená, číslice, pomlčky a `.exe`.
fn is_program_name(name: &str) -> bool {
    name.strip_suffix(".exe").is_some_and(|name| {
        (1..=40).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// Overí zoznam a prijme ho, iba keď je v ňom vyššia verzia než `running` a jeho poradie nie je
/// nižšie než `last_order`, najvyššie, aké ZORA doteraz videla.
pub fn newer(
    crypto: &dyn Crypto,
    keys: &Keys,
    list: &[u8],
    signatures: &[u8],
    running: Version,
    last_order: u64,
) -> Result<Release, Refusal> {
    let release: Release = open(crypto, keys, list, signatures)?;
    if release.version <= running {
        return Err(Refusal::NotNewer);
    }
    if release.order < last_order {
        return Err(Refusal::OlderList);
    }
    Ok(release)
}

impl ReleaseFile {
    /// Overí obsah súboru. Z dlhšieho prečíta najviac o bajt viac, než má mať.
    pub fn check(&self, crypto: &dyn Crypto, data: impl Read) -> Result<(), Refusal> {
        let limit = self.size.saturating_add(1);
        if crypto.sha256(&mut data.take(limit))? == (self.size, self.sha256) {
            Ok(())
        } else {
            Err(Refusal::DifferentFile)
        }
    }
}

/// Verzia programu, tri čísla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct Version(pub [u32; 3]);

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let number = |part: &str| {
            let plain = part == "0" || !part.starts_with('0');
            let digits = part.bytes().all(|b| b.is_ascii_digit());
            (plain && digits).then(|| part.parse().ok()).flatten()
        };
        let parts: Option<Vec<u32>> = text.split('.').map(number).collect();
        let parts = parts.and_then(|parts| parts.try_into().ok());
        parts.map(Self).ok_or("verzia musí mať tvar 1.2.3")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Deň v tvare `RRRR-MM-DD`. Neskorší je väčší.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct Date(String);

impl TryFrom<String> for Date {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let number = |from: usize, to: usize| text.get(from..to)?.parse::<u32>().ok();
        let shape = text.len() == 10
            && text.bytes().enumerate().all(|(index, b)| match index {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            });
        let month = number(5, 7).is_some_and(|month| (1..=12).contains(&month));
        let day = number(8, 10).is_some_and(|day| (1..=31).contains(&day));
        if shape && month && day {
            Ok(Self(text))
        } else {
            Err("deň musí mať tvar 2026-01-31")
        }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
