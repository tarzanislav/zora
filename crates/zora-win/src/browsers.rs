//! Prehliadače: súbor s počiatočnými nastaveniami vedľa programu, prázdne kľúče politík a či to, čo
//! v prehliadači je, zapísala ZORA.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::PathBuf;

use zora_core::browsers::Browser;
use zora_core::catalog::Hive;
use zora_core::record::{Record, replace};
use zora_core::state::{MAX_TEXT, Place, State};
use zora_core::system::{Reading, SystemError};

use crate::records::ComputerRecords;
use crate::registry::delete_empty;
use crate::security::local_app_data;
use crate::vault::{program_files, program_files_32};

/// Prehliadač si ho prečíta raz, keď ho konto otvorí prvýkrát.
const FILE: &str = "initial_preferences";
/// Starší názov. Prehliadač ho berie, iba kým nový chýba.
const OLD_FILE: &str = "master_preferences";

/// Priečinok programu, ktorý je nainštalovaný pre celý počítač. Inde ZORA súbor nehľadá ani nezapíše.
fn folder(browser: Browser) -> Result<Option<PathBuf>, SystemError> {
    let (folder, program) = match browser {
        Browser::Chrome => (r"Google\Chrome\Application", "chrome.exe"),
        Browser::Edge => (r"Microsoft\Edge\Application", "msedge.exe"),
        Browser::Firefox => return Ok(None),
    };
    let all = [program_files()?, program_files_32()?].map(|root| root.join(folder));
    Ok(all.into_iter().find(|own| own.join(program).is_file()))
}

fn failed(error: io::Error) -> SystemError {
    match error.kind() {
        ErrorKind::PermissionDenied => SystemError::Denied,
        _ => SystemError::Other(format!("súbor {FILE}: {error}")),
    }
}

/// Celý obsah súboru. Dlhý alebo v inom kódovaní by ZORA nevedela vrátiť.
pub(crate) fn read(browser: Browser) -> Result<Reading, SystemError> {
    let name = browser.name();
    let Some(folder) = folder(browser)? else {
        return Ok(Reading::Absent(format!(
            "{name}: v počítači nie je nainštalovaný pre všetky kontá"
        )));
    };
    let file = match File::open(folder.join(FILE)) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(if folder.join(OLD_FILE).exists() {
                Reading::Absent(format!(
                    "{name}: počiatočné nastavenia už má v súbore {OLD_FILE}, ZORA to nechá tak"
                ))
            } else {
                Reading::Found(State::File(None))
            });
        }
        file => file.map_err(failed)?,
    };
    let mut bytes = Vec::new();
    let read = file.take(MAX_TEXT as u64 + 1).read_to_end(&mut bytes);
    read.map_err(failed)?;
    if bytes.len() > MAX_TEXT {
        return Err(SystemError::UnexpectedType);
    }
    let text = String::from_utf8(bytes).map_err(|_| SystemError::UnexpectedType)?;
    Ok(Reading::Found(State::File(Some(text))))
}

/// Zapíše celý súbor naraz; `None` ho zmaže. Do `Program Files` sa bežné konto nedostane, odkaz tam teda
/// nastražiť nemôže.
pub(crate) fn write(browser: Browser, text: Option<&str>) -> Result<(), SystemError> {
    let folder = folder(browser)?.ok_or(SystemError::UnexpectedType)?;
    let file = folder.join(FILE);
    let done = match text {
        Some(text) => replace(&file, text),
        None => match fs::remove_file(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            done => done,
        },
    };
    done.map_err(failed)
}

/// Či si toto konto prehliadač už otvorilo. Súbor potom neprečíta.
pub(crate) fn remark(browser: Browser) -> Option<String> {
    let data = match browser {
        Browser::Chrome => r"Google\Chrome\User Data\First Run",
        Browser::Edge => r"Microsoft\Edge\User Data\First Run",
        Browser::Firefox => return None,
    };
    let opened = local_app_data().ok()?.join(data).exists();
    let name = browser.name();
    opened.then(|| {
        format!("Toto konto už {name} otvorilo, domovskú stránku si v ňom preto nastav sám")
    })
}

/// Po zmazanej politike uprace aj prázdny kľúč. Firefox by inak podľa neho ešte hlásil, že ho niekto
/// spravuje.
pub(crate) fn tidy(hive: Hive, key: &str) -> Result<(), SystemError> {
    let root = Browser::ALL
        .map(Browser::policies)
        .into_iter()
        .find(|root| {
            let start = key.get(..root.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(root))
        });
    let (Some(root), mut key) = (root, key) else {
        return Ok(());
    };
    while key.len() >= root.len() {
        delete_empty(hive, key)?;
        key = key.rsplit_once('\\').map_or("", |(parent, _)| parent);
    }
    Ok(())
}

/// Či tento stav podľa niektorého záznamu v počítači zapísala ZORA.
pub(crate) fn is_own(place: &Place, state: &State) -> bool {
    let records = ComputerRecords::default();
    let numbers = records.names().unwrap_or_default();
    let numbers = numbers.iter().filter_map(|name| name.parse().ok());
    let texts = numbers.filter_map(|number| records.read(number).ok()?);
    let runs = texts.filter_map(|text| Record::from_json(&text).ok());
    let entries = runs.flat_map(|run| run.entries);
    let mut changes = entries.flat_map(|entry| entry.changes);
    changes.any(|change| change.place.is_same(place) && change.applied == *state)
}
