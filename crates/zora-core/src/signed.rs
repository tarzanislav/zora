//! Podpísaný zoznam: overenie podpisu a až potom čítanie obsahu.
//!
//! Zoznam môže prísť odkiaľkoľvek, preto sa mu neverí. Poradie je záväzné: najprv podpis nad
//! surovými bajtmi, potom JSON, druh a verzia formátu. Rovnako sa číta zoznam verzií
//! ([`crate::release`]) aj každý ďalší druh, stačí mu vlastný [`Content`].
//!
//! Súbor s podpisom má na riadku odtlačok verejného kľúča, medzeru a podpis. Odtlačok je SHA-256
//! kľúča. Stačí jeden platný podpis; riadky cudzích kľúčov sa preskočia, lebo nová verzia môže
//! priniesť kľúč, ktorý staršia ešte nepozná.

use std::fmt;
use std::io::Read;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::system::SystemError;

/// Najväčší zoznam v bajtoch.
pub const MAX_LIST: usize = 16 * 1024;

/// Najväčší súbor s podpismi v bajtoch, asi desať riadkov.
pub const MAX_SIGNATURES: usize = 2 * 1024;

/// Podporovaná verzia formátu.
const FORMAT: u32 = 1;

/// Odtlačok SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Digest(pub [u8; 32]);

/// Verejný kľúč ECDSA P-256: súradnice X a Y za sebou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(pub [u8; 64]);

/// Podpis ECDSA P-256: čísla r a s za sebou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature(pub [u8; 64]);

/// Výpočty, ktoré robí Windows. Vďaka rozhraniu sa dá rozhodovanie skúšať všade.
pub trait Crypto {
    /// Prečíta údaje do konca po častiach a vráti ich veľkosť a odtlačok.
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError>;

    /// Či je to podpis odtlačku `message` týmto kľúčom.
    fn verify(
        &self,
        key: &PublicKey,
        message: &Digest,
        signature: &Signature,
    ) -> Result<bool, SystemError>;
}

/// Obsah podpísaného zoznamu. Neznáme pole musí odmietnuť (`deny_unknown_fields`).
pub trait Content: DeserializeOwned {
    /// Hodnota poľa `druh`. Zoznam iného druhu sa neprijme, ani keď je podpísaný.
    const KIND: &'static str;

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
    /// Chýba platný podpis známym kľúčom.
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

/// Kľúče, ktorým program verí. Prázdne znamená, že nie sú nastavené a neplatí žiadny podpis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys(Vec<PublicKey>);

impl Keys {
    /// Prečíta súbor `nastroje/verejne-kluce.txt`. Nastavené musia byť oba kľúče, alebo žiadny.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let lines = text.lines().map(str::trim);
        let mut lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        let mut value = |name| Some(lines.next()?.strip_prefix(name)?.trim());
        let (Some(main), Some(backup)) = (value("hlavny:"), value("zalozny:")) else {
            return Err("čakám riadok „hlavny:“ a po ňom „zalozny:“");
        };
        if lines.next().is_some() {
            return Err("za kľúčmi je riadok navyše");
        }
        if main.is_empty() && backup.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let (Some(main), Some(backup)) = (hex(main), hex(backup)) else {
            return Err("kľúč musí mať 128 malých šestnástkových číslic a nastavené musia byť oba");
        };
        if main == backup {
            return Err("hlavný a záložný kľúč sú rovnaké");
        }
        Ok(Self(vec![PublicKey(main), PublicKey(backup)]))
    }

    /// Nastavené kľúče.
    pub fn as_slice(&self) -> &[PublicKey] {
        &self.0
    }
}

/// Overí podpis a prečíta zoznam.
pub fn open<T: Content>(
    crypto: &dyn Crypto,
    keys: &Keys,
    list: &[u8],
    signatures: &[u8],
) -> Result<T, Refusal> {
    if keys.0.is_empty() {
        return Err(Refusal::NoKeys);
    }
    if list.len() > MAX_LIST || signatures.len() > MAX_SIGNATURES {
        return Err(Refusal::TooLong);
    }
    if !is_signed(crypto, keys, list, signatures)? {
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

fn is_signed(
    crypto: &dyn Crypto,
    keys: &Keys,
    list: &[u8],
    signatures: &[u8],
) -> Result<bool, SystemError> {
    let Some(signatures) = parse_signatures(signatures) else {
        return Ok(false);
    };
    let (_, message) = crypto.sha256(&mut &*list)?;
    for key in &keys.0 {
        let (_, fingerprint) = crypto.sha256(&mut key.0.as_slice())?;
        for (signer, signature) in &signatures {
            if *signer == fingerprint && crypto.verify(key, &message, signature)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Pri jedinom riadku iného tvaru neplatí celý súbor.
fn parse_signatures(bytes: &[u8]) -> Option<Vec<(Digest, Signature)>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let line = |line: &str| {
        let (signer, signature) = line.split_once(' ')?;
        Some((Digest(hex(signer)?), Signature(hex(signature)?)))
    };
    text.lines().map(line).collect()
}

/// Presne `N` bajtov zapísaných malými šestnástkovými číslicami.
fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    let is_digit = |b: &u8| b.is_ascii_digit() || (b'a'..=b'f').contains(b);
    if digits.len() != 2 * N || !digits.iter().all(is_digit) {
        return None;
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * index..2 * index + 2)?, 16).ok()?;
    }
    Some(bytes)
}

impl TryFrom<String> for Digest {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        hex(&text)
            .map(Self)
            .ok_or("odtlačok musí mať 64 malých šestnástkových číslic")
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}
