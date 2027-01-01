//! Tajné kľúče v súboroch. Každý má vlastný súbor pomenovaný podľa svojho verejného kľúča, takže sa dva
//! nepomýlia a nový nikdy neprepíše starý.

use std::fs;
use std::path::{Path, PathBuf};

use zora_sign::{p384, rovnake, slhdsa, zotri};

use crate::{Hidden, System, outside_repository};

/// Prípona súboru s kľúčom.
const EXTENSION: &str = "kluc";

/// Druh podpisu, na ktorý je kľúč.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// ECDSA P-384. V súbore je iba vtedy, keď vlastník nemá hardvérový kľúč.
    P384,
    /// SLH-DSA-SHA2-128s.
    Slhdsa,
}

impl Kind {
    /// Názov v príkazoch aj v názve súboru.
    pub fn name(self) -> &'static str {
        match self {
            Self::P384 => "p384",
            Self::Slhdsa => "slhdsa",
        }
    }

    /// Druh podľa názvu.
    pub fn named(name: &str) -> Option<Self> {
        [Self::P384, Self::Slhdsa]
            .into_iter()
            .find(|kind| kind.name() == name)
    }

    /// Značka druhu v súbore a v zálohe.
    fn mark(self) -> u8 {
        match self {
            Self::P384 => 1,
            Self::Slhdsa => 2,
        }
    }

    fn size(self) -> usize {
        match self {
            Self::P384 => 48,
            Self::Slhdsa => slhdsa::TAJNY_B,
        }
    }
}

/// Jeden tajný kľúč.
pub struct Key {
    kind: Kind,
    secret: Hidden,
    public: String,
}

impl Key {
    /// Vytvorí nový z náhody systému.
    pub fn new(system: &dyn System, kind: Kind) -> Result<Self, String> {
        let secret = match kind {
            Kind::P384 => {
                let mut random = [0; 56];
                system.random(&mut random)?;
                let mut secret = p384::tajny_kluc(&random);
                zotri(&mut random);
                let hidden = Hidden::new(secret.to_vec());
                zotri(&mut secret);
                hidden
            }
            Kind::Slhdsa => {
                let mut random = [0; slhdsa::SEMENA_B];
                system.random(&mut random)?;
                let (mut secret, _) = slhdsa::kluce_zo_semien(&random);
                zotri(&mut random);
                let hidden = Hidden::new(secret.to_vec());
                zotri(&mut secret);
                hidden
            }
        };
        Self::check(kind, secret).ok_or_else(|| "kľúč sa nepodarilo vytvoriť".to_owned())
    }

    /// Prijme iba bajty, ktoré sú naozaj kľúčom, a spočíta k nim verejný.
    fn check(kind: Kind, secret: Hidden) -> Option<Self> {
        let public = match kind {
            Kind::P384 => {
                let mut bytes: [u8; 48] = secret.bytes().try_into().ok()?;
                // Podpis odmietne nulu aj príliš veľké číslo.
                let usable = p384::podpis_ecdsa(&bytes, &[0; 48]).is_some();
                let public = p384::verejny_kluc(&bytes);
                zotri(&mut bytes);
                usable.then(|| hex(&public))?
            }
            Kind::Slhdsa => {
                let mut bytes: [u8; slhdsa::TAJNY_B] = secret.bytes().try_into().ok()?;
                let public = slhdsa::verejny_kluc(&bytes);
                zotri(&mut bytes);
                hex(&public?)
            }
        };
        Some(Self {
            kind,
            secret,
            public,
        })
    }

    /// Druh kľúča.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Verejný kľúč malými šestnástkovými číslicami, ako patrí do zoznamu kľúčov.
    pub fn public(&self) -> &str {
        &self.public
    }

    /// Tajné bajty, iba na podpis.
    pub(crate) fn secret(&self) -> &[u8] {
        self.secret.bytes()
    }

    fn file(&self) -> String {
        file(self.kind, &self.public)
    }
}

/// Všetky kľúče za sebou: značka druhu a tajné bajty. Dĺžku určuje druh.
pub(crate) fn join(keys: &[Key]) -> Hidden {
    // Miesto sa vyhradí naraz. Zväčšovanie by v pamäti nechalo neprepísané kópie.
    let size = keys.iter().map(|key| 1 + key.kind.size()).sum();
    let mut bytes = Vec::with_capacity(size);
    for key in keys {
        bytes.push(key.kind.mark());
        bytes.extend_from_slice(key.secret());
    }
    Hidden::new(bytes)
}

/// Opak [`join`].
pub(crate) fn split(bytes: &Hidden) -> Option<Vec<Key>> {
    let mut rest = bytes.bytes();
    let mut keys = Vec::new();
    while let Some((mark, after)) = rest.split_first() {
        let mut kinds = [Kind::P384, Kind::Slhdsa].into_iter();
        let kind = kinds.find(|kind| kind.mark() == *mark)?;
        let (secret, after) = after.split_at_checked(kind.size())?;
        keys.push(Key::check(kind, Hidden::new(secret.to_vec()))?);
        rest = after;
    }
    Some(keys)
}

/// Názov súboru: druh a koniec verejného kľúča.
fn file(kind: Kind, public: &str) -> String {
    let end = public.get(public.len().saturating_sub(16)..);
    format!("{}-{}.{EXTENSION}", kind.name(), end.unwrap_or_default())
}

/// Uloží kľúč do priečinka a hneď ho skúšobne otvorí. Keď tam ten istý už je, nechá ho tak.
pub fn store(system: &dyn System, folder: &Path, key: &Key) -> Result<PathBuf, String> {
    let failed = |error| format!("{}: {error}", folder.display());
    fs::create_dir_all(folder).map_err(failed)?;
    outside_repository(folder)?;
    let path = folder.join(key.file());
    if fs::symlink_metadata(&path).is_ok() {
        // Kľúč z iného počítača by sa tu otvoriť nedal. Nahradiť ho môže iba človek.
        open(system, &path, key).map_err(|error| {
            format!("{error}. Súbor premenuj a skús to znova, nástroj ho neprepíše")
        })?;
        return Ok(path);
    }
    let content = system.protect(&join(std::slice::from_ref(key)))?;
    let shown = |error| format!("{}: {error}", path.display());
    system.create_private(&path, &content).map_err(shown)?;
    if let Err(error) = open(system, &path, key) {
        // Súbor sme práve založili my a nedá sa použiť.
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

/// Otvorí súbor a overí, že je v ňom tento kľúč.
fn open(system: &dyn System, path: &Path, key: &Key) -> Result<(), String> {
    let found = read(system, path)?;
    if found.kind == key.kind && rovnake(found.secret(), key.secret()) {
        Ok(())
    } else {
        Err(format!("{}: je v ňom iný kľúč", path.display()))
    }
}

fn read(system: &dyn System, path: &Path) -> Result<Key, String> {
    let shown = |error: String| format!("{}: {error}", path.display());
    let content = fs::read(path).map_err(|error| shown(error.to_string()))?;
    let bytes = system.unprotect(&content).map_err(|error| {
        shown(format!(
            "kľúč sa nedá otvoriť, patrí inému kontu alebo počítaču ({error})"
        ))
    })?;
    match split(&bytes).map(|mut keys| (keys.pop(), keys.len())) {
        Some((Some(key), 0)) => Ok(key),
        _ => Err(shown("nie je to súbor s kľúčom ZORY".to_owned())),
    }
}

/// Nájde tajný kľúč, ktorý patrí k tomuto verejnému.
pub fn find(system: &dyn System, folder: &Path, kind: Kind, public: &str) -> Result<Key, String> {
    let path = folder.join(file(kind, public));
    if fs::symlink_metadata(&path).is_err() {
        return Err(format!(
            "chýba {}. Obnov ho zo zálohy skriptom obnova-klucov.ps1",
            path.display()
        ));
    }
    let key = read(system, &path)?;
    if key.kind == kind && key.public == public {
        Ok(key)
    } else {
        Err(format!("{}: je v ňom iný kľúč", path.display()))
    }
}

/// Všetky kľúče v priečinku. Jediný nečitateľný je chyba: záloha bez neho by vyzerala ako úplná.
pub fn all(system: &dyn System, folder: &Path) -> Result<Vec<Key>, String> {
    let failed = |error| format!("{}: {error}", folder.display());
    let mut paths = Vec::new();
    for file in fs::read_dir(folder).map_err(failed)? {
        let path = file.map_err(failed)?.path();
        if path.extension().is_some_and(|end| end == EXTENSION) {
            paths.push(path);
        }
    }
    paths.sort();
    paths.iter().map(|path| read(system, path)).collect()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Bajty z malých šestnástkových číslic.
pub(crate) fn from_hex(text: &str) -> Option<Vec<u8>> {
    let is_digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if !text.len().is_multiple_of(2) || !text.bytes().all(is_digit) {
        return None;
    }
    let byte = |index| u8::from_str_radix(text.get(index..index + 2)?, 16).ok();
    (0..text.len()).step_by(2).map(byte).collect()
}
