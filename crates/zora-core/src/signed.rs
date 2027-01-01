//! Podpísaný zoznam: overenie podpisu a až potom čítanie obsahu.
//!
//! Zoznam môže prísť odkiaľkoľvek, preto sa mu neverí. Poradie je záväzné: najprv podpis nad
//! surovými bajtmi, potom JSON, druh a verzia formátu. Rovnako sa číta zoznam verzií
//! ([`crate::release`]) aj každý ďalší druh, stačí mu vlastný [`Content`].
//!
//! Podpis tvoria dva podpisy tých istých bajtov, ECDSA P-384 a SLH-DSA-SHA2-128s. Platí, iba keď sedia
//! oba a oba patria jednej dvojici kľúčov. Súbor podpisu má jediný možný tvar a pevnú dĺžku; opisuje ho
//! [`dvojpodpis`].

use std::fmt;
use std::io::Read;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use zora_sign::dvojpodpis::{self, VerejneKluce};
use zora_sign::{Odtlacok, sha2};

use crate::system::SystemError;

/// Najväčší zoznam v bajtoch.
pub const MAX_LIST: usize = 16 * 1024;

/// Presná dĺžka súboru podpisu v bajtoch.
pub const SIGNATURE_SIZE: usize = dvojpodpis::TEXT_B;

/// Podporovaná verzia formátu.
const FORMAT: u32 = 1;

/// Odtlačok SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Digest(pub [u8; 32]);

/// Odtlačok súboru počíta Windows, ktorý na to využije procesor. Vďaka rozhraniu sa dá rozhodovanie
/// skúšať všade.
pub trait Digests {
    /// Prečíta údaje do konca po častiach a vráti ich veľkosť a odtlačok.
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError>;
}

/// Obsah podpísaného zoznamu. Neznáme pole musí odmietnuť (`deny_unknown_fields`).
pub trait Content: DeserializeOwned {
    /// Hodnota poľa `druh`. Zoznam iného druhu sa neprijme, ani keď je podpísaný.
    const KIND: &'static str;

    /// Účel, na ktorý je podpis. Podpis na iný účel tu neplatí.
    const CONTEXT: &'static str;

    /// Pravidlá, ktoré nevyjadria typy. Chyba je dôvod pre človeka.
    fn check(&self) -> Result<(), &'static str>;
}

/// Prečo sa zoznam alebo súbor neprijal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Program nemá zabudované kľúče.
    NoKeys,
    /// Zoznam alebo podpis je dlhší, než smie byť.
    TooLong,
    /// Chýba platný podpis známou dvojicou kľúčov.
    BadSignature,
    /// Podpísaný je iný druh zoznamu.
    WrongKind,
    /// Novší formát, tejto verzii nezrozumiteľný.
    UnknownFormat,
    /// Podpis platí, obsah však nie je správny.
    Damaged(String),
    /// Verzia nie je vyššia než tá, ktorá beží.
    NotNewer,
    /// Zoznam je starší než ten, ktorý ZORA už videla.
    OlderList,
    /// Súbor má inú veľkosť alebo odtlačok.
    DifferentFile,
    /// Windows nevedel počítať alebo sa súbor nedal prečítať.
    Failed(SystemError),
}

impl From<SystemError> for Refusal {
    fn from(error: SystemError) -> Self {
        Self::Failed(error)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoKeys => "program nemá nastavené kľúče na overenie podpisu",
            Self::TooLong => "zoznam alebo jeho podpis je príliš dlhý",
            Self::BadSignature => "podpis nie je platný",
            Self::WrongKind => "je to podpísaný zoznam iného druhu",
            Self::UnknownFormat => "zoznam má novší formát, novú verziu stiahni ručne",
            Self::Damaged(reason) => return write!(f, "zoznam je poškodený: {reason}"),
            Self::NotNewer => "verzia nie je novšia",
            Self::OlderList => "zoznam je starší než ten, ktorý ZORA už videla",
            Self::DifferentFile => "súbor nie je ten, ktorý bol podpísaný",
            Self::Failed(error) => return error.fmt(f),
        })
    }
}

impl std::error::Error for Refusal {}

/// Dvojica verejných kľúčov, zapísaná malými šestnástkovými číslicami.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    /// Bod krivky P-384 bez skrátenia, 194 číslic od `04`.
    pub p384: String,
    /// Kľúč SLH-DSA, 64 číslic.
    pub slhdsa: String,
}

impl Pair {
    fn new(p384: &str, slhdsa: &str) -> Result<Self, &'static str> {
        if !is_hex(p384, 194) || !p384.starts_with("04") {
            return Err("kľúč P-384 musí mať 194 malých šestnástkových číslic a začínať sa 04");
        }
        if !is_hex(slhdsa, 64) {
            return Err("kľúč SLH-DSA musí mať 64 malých šestnástkových číslic");
        }
        let pair = Self {
            p384: p384.to_owned(),
            slhdsa: slhdsa.to_owned(),
        };
        if dvojpodpis::su_skusobne(&pair.keys()) {
            return Err("je to verejný skúšobný kľúč, podpisovať ním vie každý");
        }
        Ok(pair)
    }

    fn keys(&self) -> VerejneKluce<'_> {
        VerejneKluce {
            p384: &self.p384,
            slhdsa: &self.slhdsa,
        }
    }

    /// Nájde preklep, ktorý tvar neprezradí: kľúč P-384 mimo krivky.
    pub fn check(&self) -> Result<(), String> {
        dvojpodpis::skontroluj_kluce(&self.keys()).map_err(|error| error.to_string())
    }

    /// Odtlačok oboch kľúčov naraz, na porovnanie s tým, čo má vlastník na papieri.
    pub fn fingerprint(&self) -> Digest {
        let digest = sha2::Sha256::z(format!("{}\n{}", self.p384, self.slhdsa).as_bytes());
        let mut bytes = [0; 32];
        bytes.copy_from_slice(&digest);
        Digest(bytes)
    }

    fn signed(&self, context: &str, list: &[u8], signature: &str) -> bool {
        dvojpodpis::over(&self.keys(), context, list, signature).is_ok()
    }
}

/// Kľúče, ktorým program verí: hlavná a záložná dvojica. Prázdne znamená, že nie sú nastavené a neplatí
/// žiadny podpis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys(Vec<Pair>);

impl Keys {
    /// Prečíta súbor `nastroje/verejne-kluce.txt`. Nastavené musia byť obe dvojice, alebo žiadna.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let lines = text.lines().map(str::trim);
        let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        let mut value = |name| Some(lines.next()?.strip_prefix(name)?.trim());
        let (Some(main), Some(main_second), Some(backup), Some(backup_second)) = (
            value("hlavny-p384:"),
            value("hlavny-slhdsa:"),
            value("zalozny-p384:"),
            value("zalozny-slhdsa:"),
        ) else {
            return Err(
                "čakám riadky „hlavny-p384:“, „hlavny-slhdsa:“, „zalozny-p384:“ a „zalozny-slhdsa:“ \
                 v tomto poradí",
            );
        };
        if lines.next().is_some() {
            return Err("za kľúčmi je riadok navyše");
        }
        let all = [main, main_second, backup, backup_second];
        if all.iter().all(|key| key.is_empty()) {
            return Ok(Self(Vec::new()));
        }
        if all.iter().any(|key| key.is_empty()) {
            return Err("nastavené musia byť všetky štyri kľúče, alebo žiadny");
        }
        // Spoločný kľúč P-384 by znamenal, že strata jedného zariadenia vezme obe dvojice.
        if main == backup {
            return Err("hlavný a záložný kľúč P-384 sú rovnaké");
        }
        Ok(Self(vec![
            Pair::new(main, main_second)?,
            Pair::new(backup, backup_second)?,
        ]))
    }

    /// Nastavené dvojice, hlavná prvá.
    pub fn as_slice(&self) -> &[Pair] {
        &self.0
    }

    /// Dvojica, ktorá tento zoznam podpísala. Oba podpisy musia patriť jej; polovica z každej nestačí.
    pub fn signer<T: Content>(&self, list: &[u8], signature: &[u8]) -> Option<&Pair> {
        let signature = std::str::from_utf8(signature).ok()?;
        let mut pairs = self.0.iter();
        pairs.find(|pair| pair.signed(T::CONTEXT, list, signature))
    }
}

/// Overí podpis a prečíta zoznam.
pub fn open<T: Content>(keys: &Keys, list: &[u8], signature: &[u8]) -> Result<T, Refusal> {
    if keys.0.is_empty() {
        return Err(Refusal::NoKeys);
    }
    if list.len() > MAX_LIST || signature.len() > SIGNATURE_SIZE {
        return Err(Refusal::TooLong);
    }
    if keys.signer::<T>(list, signature).is_none() {
        return Err(Refusal::BadSignature);
    }

    /// Tieto dve polia má každý formát, aj budúci. Čítajú sa prvé, aby novší zoznam ohlásil
    /// formát, a nie neznáme pole.
    #[derive(Deserialize)]
    struct Header {
        format: u32,
        druh: String,
    }
    let damaged = |error: serde_json::Error| Refusal::Damaged(error.to_string());
    let header: Header = serde_json::from_slice(list).map_err(damaged)?;
    if header.druh != T::KIND {
        return Err(Refusal::WrongKind);
    }
    if header.format != FORMAT {
        return Err(Refusal::UnknownFormat);
    }
    let content: T = serde_json::from_slice(list).map_err(damaged)?;
    match content.check() {
        Ok(()) => Ok(content),
        Err(reason) => Err(Refusal::Damaged(reason.to_owned())),
    }
}

/// Presne `length` malých šestnástkových číslic.
fn is_hex(text: &str, length: usize) -> bool {
    let is_digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    text.len() == length && text.bytes().all(is_digit)
}

impl TryFrom<String> for Digest {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let wrong = "odtlačok musí mať 64 malých šestnástkových číslic";
        if !is_hex(&text, 64) {
            return Err(wrong);
        }
        let mut bytes = [0; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            let digits = &text[2 * index..2 * index + 2];
            *byte = u8::from_str_radix(digits, 16).map_err(|_| wrong)?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}
