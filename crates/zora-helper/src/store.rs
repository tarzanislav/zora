//! Záznamy vrátenia, jeden na každý beh.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use zora_core::record::Record;

/// Miesto so záznamami: okno ich má v priečinku konta, skrytá časť v registri počítača.
///
/// Beh je označený časom svojho začiatku v milisekundách, takže najväčšie číslo je posledný.
pub trait Records {
    /// Čísla všetkých behov. Čo číslo nie je, to sa preskočí.
    fn numbers(&self) -> Result<Vec<u64>, String>;

    /// Obsadí číslo pre nový beh. Ak ho má niekto iný, vráti `false` a nič nezmení.
    fn claim(&self, number: u64) -> Result<bool, String>;

    /// Prečíta záznam. Obsadený beh, do ktorého sa ešte nič nezapísalo, nič ani nezmenil.
    fn load(&self, number: u64) -> Result<Record, String>;

    /// Trvalo uloží záznam behu, ktorý obsadil volajúci.
    fn save(&self, number: u64, record: &Record) -> Result<(), String>;

    /// Zmaže záznam behu, ktorý už netreba. Chýbajúci neprekáža.
    fn remove(&self, number: u64) -> Result<(), String>;
}

/// Najvyššie obsadené číslo.
pub(crate) fn last_number(records: &dyn Records) -> Result<Option<u64>, String> {
    Ok(records.numbers()?.into_iter().max())
}

/// Posledný beh, ktorý niečo zmenil: jeho číslo a záznam. Prázdny záznam ostane po násilne
/// ukončenom programe a skorší beh zakryť nesmie.
pub(crate) fn newest(records: &dyn Records) -> Result<Option<(u64, Record)>, String> {
    let mut numbers = records.numbers()?;
    numbers.sort_unstable();
    while let Some(number) = numbers.pop() {
        let record = records.load(number)?;
        if !record.entries.is_empty() {
            return Ok(Some((number, record)));
        }
    }
    Ok(None)
}

/// Začne nový beh a vráti jeho číslo: dnešný čas, vždy však viac než všetky doterajšie. Hodiny nového
/// počítača bývajú posunuté a poradie behov sa pokaziť nesmie. Dve ZORY naraz nikdy nedostanú to
/// isté číslo.
pub fn begin(records: &dyn Records) -> Result<u64, String> {
    let next = |number: u64| {
        let next = number.checked_add(1);
        next.ok_or_else(|| "záznam má neprípustné číslo".to_owned())
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64);
    let mut number = match last_number(records)? {
        Some(last) => next(last)?.max(now),
        None => now,
    };
    while !records.claim(number)? {
        number = next(number)?;
    }
    Ok(number)
}

/// Priečinok so záznamami, na každý beh jeden súbor. Vznikne až s prvým behom.
#[derive(Debug)]
pub struct Folder(PathBuf);

impl Folder {
    /// Záznamy v tomto priečinku.
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn path(&self, number: u64) -> PathBuf {
        self.0.join(format!("{number}.json"))
    }

    fn error(&self, error: &std::io::Error) -> String {
        format!("priečinok {}: {error}", self.0.display())
    }
}

impl Records for Folder {
    fn numbers(&self) -> Result<Vec<u64>, String> {
        let files = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            result => result.map_err(|error| self.error(&error))?,
        };
        let mut numbers = Vec::new();
        for file in files {
            let name = file.map_err(|error| self.error(&error))?.file_name();
            let number = name.to_str().and_then(|name| name.strip_suffix(".json"));
            numbers.extend(number.and_then(run_number));
        }
        Ok(numbers)
    }

    fn claim(&self, number: u64) -> Result<bool, String> {
        fs::create_dir_all(&self.0).map_err(|error| self.error(&error))?;
        match File::create_new(self.path(number)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(self.error(&error)),
        }
    }

    fn load(&self, number: u64) -> Result<Record, String> {
        let file = File::open(self.path(number)).map_err(|error| self.error(&error))?;
        let size = file.metadata().map_err(|error| self.error(&error))?.len();
        if size == 0 {
            return Ok(Record::default());
        }
        Record::read(file).map_err(|reason| format!("{}: {reason}", self.path(number).display()))
    }

    fn save(&self, number: u64, record: &Record) -> Result<(), String> {
        record.save(&self.path(number))
    }

    fn remove(&self, number: u64) -> Result<(), String> {
        match fs::remove_file(self.path(number)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(self.error(&error)),
            _ => Ok(()),
        }
    }
}

/// Číslo behu z jeho názvu. Iný zápis toho istého čísla, napríklad s nulou na začiatku, by ukázal
/// na iný záznam, preto sa neuzná.
pub fn run_number(name: &str) -> Option<u64> {
    let number: u64 = name.parse().ok()?;
    (number.to_string() == name).then_some(number)
}
