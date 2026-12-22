//! Priečinok so záznamami vrátenia, jeden súbor na jeden beh.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use zora_core::record::Record;

/// Otvorí súbor záznamu na čítanie a podľa potreby overí, že mu možno veriť.
type Open = fn(&Path) -> Result<File, String>;

/// Priečinok so záznamami.
///
/// Súbor sa volá podľa času začiatku behu v milisekundách, takže najväčšie číslo je posledný beh.
#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    open: Open,
    /// Overený priečinok ostáva otvorený, aby ho nikto nevymenil, kým sa s ním pracuje.
    _held: Option<File>,
}

impl Store {
    /// Priečinok so záznamami. `held` je jeho otvorený deskriptor, ak ho treba držať.
    pub fn new(folder: PathBuf, held: Option<File>, open: Open) -> Self {
        Self {
            folder,
            open,
            _held: held,
        }
    }

    fn path(&self, number: u64) -> PathBuf {
        self.folder.join(format!("{number}.json"))
    }

    fn error(&self, error: &std::io::Error) -> String {
        format!("priečinok {}: {error}", self.folder.display())
    }

    /// Číslo posledného behu. Iné súbory v priečinku sa preskočia.
    pub fn newest(&self) -> Result<Option<u64>, String> {
        let mut newest = None;
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            result => result.map_err(|error| self.error(&error))?,
        };
        for file in files {
            let file = file.map_err(|error| self.error(&error))?;
            let name = file.file_name();
            let number = name.to_str().and_then(|name| name.strip_suffix(".json"));
            let number = number.and_then(|number| number.parse().ok());
            // Iný zápis toho istého čísla, napríklad s nulou na začiatku, by našiel iný súbor.
            newest = newest.max(number.filter(|n| self.path(*n).file_name() == Some(&name)));
        }
        Ok(newest)
    }

    /// Číslo pre nový beh: dnešný čas, vždy však vyššie než všetky doterajšie aj než `after`.
    /// Hodiny nového počítača bývajú posunuté a poradie behov sa pokaziť nesmie.
    pub fn next(&self, after: Option<u64>) -> Result<u64, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_millis() as u64);
        match self.newest()?.max(after) {
            None => Ok(now),
            Some(last) => last
                .checked_add(1)
                .map(|next| next.max(now))
                .ok_or_else(|| "záznam má neprípustné číslo".to_owned()),
        }
    }

    /// Prečíta záznam behu.
    pub fn load(&self, number: u64) -> Result<Record, String> {
        let path = self.path(number);
        (self.open)(&path)
            .and_then(Record::read)
            .map_err(|reason| format!("záznam {}: {reason}", path.display()))
    }

    /// Uloží záznam behu. Priečinok vznikne až tu, samo pozeranie po sebe nič nenechá.
    pub fn save(&self, number: u64, record: &Record) -> Result<(), String> {
        fs::create_dir_all(&self.folder).map_err(|error| self.error(&error))?;
        record.save(&self.path(number))
    }

    /// Zmaže záznam behu, ktorý už netreba. Chýbajúci neprekáža.
    pub fn remove(&self, number: u64) -> Result<(), String> {
        match fs::remove_file(self.path(number)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(self.error(&error)),
            _ => Ok(()),
        }
    }
}
