//! Profily na disku: kde sú, ako sa čítajú a ukladajú. Čo v nich smie byť, určuje
//! [`zora_core::profile`].
//!
//! Okno pošle iba názov a jedno z dvoch miest, cestu nikdy.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zora_core::catalog::Setting;
use zora_core::choice::Choice;
use zora_core::names::Named;
use zora_core::profile::{Address, Loaded, Profile, Theme, check_name};
use zora_core::record::replace;
use zora_core::startup::Item;

use crate::diary;
use crate::log::{hold, own_folder};
use crate::run::Host;

/// Priečinok s profilmi v profile konta.
const FOLDER: &str = "profily";
const EXTENSION: &str = ".json";
/// Viac profilov by sa v zozname nedalo nájsť.
const MAX_LISTED: usize = 200;

/// Kde profil je.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shelf {
    /// Vedľa programu.
    Program,
    /// V priečinku ZORY v profile konta.
    Account,
}

/// Profil v zozname.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Listed {
    pub shelf: Shelf,
    pub name: String,
}

/// Prečítaný profil pre okno.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Opened {
    look: Option<String>,
    theme: Option<Theme>,
    choices: Vec<Choice>,
    drive: Option<Address>,
    /// Či má byť zapnutý podrobný denník, ak to profil určuje.
    pub diary: Option<bool>,
    /// Či smie ZORA zisťovať novú verziu, ak to profil určuje.
    pub updates: Option<bool>,
    /// Na čo upozorniť.
    notes: Vec<String>,
}

/// Čo chce okno uložiť.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub shelf: Shelf,
    pub name: String,
    pub look: Option<String>,
    pub theme: Option<Theme>,
    pub choices: Vec<Choice>,
    /// Sieťový disk, ak je medzi vybranými. Heslo sa sem poslať nedá, pole naň tu nie je.
    pub drive: Option<Address>,
    /// Človek chce v profile aj názov počítača.
    pub unique: bool,
    /// Človek potvrdil prepísanie.
    pub replace: bool,
}

/// Ako dopadlo ukladanie.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Saved {
    Done {
        notes: Vec<String>,
    },
    /// Taký súbor už je, treba sa opýtať.
    Exists,
    /// Vedľa programu sa nedá zapisovať, treba ponúknuť iné miesto.
    Elsewhere {
        reason: String,
    },
}

fn folder(host: &Host<'_>, shelf: Shelf) -> Option<PathBuf> {
    match shelf {
        Shelf::Program => host.beside.clone(),
        Shelf::Account => Some(host.data.as_ref()?.join(FOLDER)),
    }
}

/// Profily na oboch miestach, najprv tie vedľa programu. Priečinok, ktorý sa nedá čítať, je prázdny.
pub fn list(host: &Host<'_>) -> Vec<Listed> {
    let mut found = BTreeSet::new();
    for shelf in [Shelf::Program, Shelf::Account] {
        let files = folder(host, shelf).and_then(|folder| fs::read_dir(folder).ok());
        for file in files.into_iter().flatten().flatten() {
            let name = file.file_name();
            let name = name.to_str().and_then(|name| name.strip_suffix(EXTENSION));
            let name = name.filter(|name| check_name(name).is_ok());
            // Odkaz obyčajný súbor nie je.
            if let (Some(name), Ok(true)) = (name, file.file_type().map(|kind| kind.is_file())) {
                let name = name.to_owned();
                found.insert(Listed { shelf, name });
            }
        }
    }
    found.into_iter().take(MAX_LISTED).collect()
}

/// Prečíta profil. `None` znamená, že tam nie je.
pub fn read(
    host: &Host<'_>,
    shelf: Shelf,
    name: &str,
    catalog: &[Setting],
) -> Result<Option<Loaded>, String> {
    check_name(name)?;
    let Some(folder) = folder(host, shelf) else {
        return Ok(None);
    };
    match open(&folder.join(format!("{name}{EXTENSION}"))) {
        Ok(file) => Profile::read(file, catalog, &others(host)).map(Some),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Súbor sa nedá otvoriť: {error}")),
    }
}

/// Čo smie byť v profile okrem volieb katalógu: programy a aplikácie na odobratie.
fn others<'a>(host: &Host<'a>) -> Vec<(&'a str, &'a str)> {
    let programs = host.shop.programs.iter();
    let programs = programs.map(|program| (program.id.as_str(), program.name.as_str()));
    let apps = host.cleanup.apps.iter();
    let apps = apps.map(|app| (app.id.as_str(), app.name.as_str()));
    programs.chain(apps).collect()
}

/// Otvorí iba obyčajný súbor. Odkaz by mohol viesť k súboru, ku ktorému sa má dostať iba program.
fn open(path: &Path) -> io::Result<File> {
    // Kým sa súbor číta, nikto ho odkazom nenahradí.
    #[cfg(windows)]
    let _held = zora_win::files::hold_file(path)?;
    if !fs::symlink_metadata(path)?.is_file() {
        let reason = "nie je to obyčajný súbor";
        return Err(io::Error::new(ErrorKind::InvalidInput, reason));
    }
    File::open(path)
}

/// Prečíta profil pre okno.
pub fn load(
    host: &Host<'_>,
    shelf: Shelf,
    name: &str,
    catalog: &[Setting],
) -> Result<Opened, String> {
    let loaded = read(host, shelf, name, catalog)?.ok_or("Tento profil tu už nie je.")?;
    let mut notes: Vec<String> = loaded.left_out().into_iter().collect();
    let Profile {
        look,
        theme,
        mut choices,
        drive,
        diary,
        updates,
    } = loaded.profile;
    if diary == Some(false) {
        notes.push("Podrobný denník je podľa profilu vypnutý.".to_owned());
    }
    if updates == Some(false) {
        notes.push("Novú verziu ZORA podľa profilu nezisťuje.".to_owned());
    }
    let all = choices.len();
    // Programy a aplikácie na odobratie, ktoré táto verzia nepozná, vynechalo už čítanie.
    choices.retain(|choice| {
        Item::parse(&choice.id).is_none() || catalog.iter().any(|setting| setting.id == choice.id)
    });
    if choices.len() < all {
        let missing = all - choices.len();
        notes.push(format!(
            "Programy, ktoré sa tu po štarte nespúšťajú, sa vynechali: {missing}."
        ));
    }
    if choices.iter().any(|choice| is_unique(choice, catalog)) {
        notes.push(
            "Nastaví aj názov počítača. Dva počítače v sieti ho nesmú mať rovnaký.".to_owned(),
        );
    }
    let in_browsers = |choice: &Choice| {
        let setting = catalog.iter().find(|setting| setting.id == choice.id);
        let field = setting.and_then(Setting::field);
        field.is_some_and(|field| field.name.is_in_browsers())
    };
    if choices.iter().any(in_browsers) {
        notes.push(
            "Má aj odkazy alebo domovskú stránku do prehliadačov. Pred spustením si ich skontroluj."
                .to_owned(),
        );
    }
    let apps = choices
        .iter()
        .filter(|choice| choice.id.starts_with(zora_core::apps::PREFIX));
    let apps = apps.count();
    if apps > 0 {
        notes.push(format!(
            "Označil aj aplikácie, ktoré ZORA z tvojho konta odoberie ({apps}). Pred spustením si ich \
             skontroluj."
        ));
    }
    if drive.as_ref().is_some_and(|drive| !drive.user.is_empty()) {
        notes.push("K sieťovému disku dopíš heslo, v profile nikdy nie je.".to_owned());
    }
    Ok(Opened {
        look,
        theme,
        choices,
        drive,
        diary,
        updates,
        notes,
    })
}

/// Uloží výber; `updates` hovorí, či ZORA smie zisťovať novú verziu. Existujúci súbor prepíše, iba keď to človek potvrdil.
pub fn save(
    host: &Host<'_>,
    draft: Draft,
    updates: bool,
    catalog: &[Setting],
) -> Result<Saved, String> {
    check_name(&draft.name)?;
    let mut notes = Vec::new();
    let mut choices = draft.choices;
    let all = choices.len();
    choices.retain(|choice| draft.unique || !is_unique(choice, catalog));
    if choices.len() < all {
        notes.push("Názov počítača sa neuložil, každý počítač ho má mať iný.".to_owned());
    }
    let profile = Profile {
        look: draft.look,
        theme: draft.theme,
        choices,
        drive: None,
        // Zapnutý je bežný stav, o ňom profil mlčí.
        diary: (!diary::is_on()).then_some(false),
        updates: (!updates).then_some(false),
    };
    let profile = profile.with_drive(draft.drive)?;
    let text = profile.to_json(catalog, &others(host))?;
    match write(host, draft.shelf, &draft.name, &text, draft.replace) {
        Ok(true) => Ok(Saved::Done { notes }),
        Ok(false) => Ok(Saved::Exists),
        Err(error) if draft.shelf == Shelf::Program => Ok(Saved::Elsewhere {
            reason: error.to_string(),
        }),
        Err(error) => Err(format!("Profil sa nedá uložiť: {error}")),
    }
}

/// Či voľba mení názov počítača.
pub fn is_unique(choice: &Choice, catalog: &[Setting]) -> bool {
    let setting = catalog.iter().find(|setting| setting.id == choice.id);
    let field = setting.and_then(Setting::field);
    field.is_some_and(|field| field.name == Named::Computer)
}

/// Zapíše súbor; `false` znamená, že už je a prepísať sa nemal.
fn write(
    host: &Host<'_>,
    shelf: Shelf,
    name: &str,
    text: &str,
    overwrite: bool,
) -> io::Result<bool> {
    let (folder, _held) = match shelf {
        Shelf::Account => {
            let data = host.data.as_ref().ok_or(ErrorKind::NotFound)?;
            fs::create_dir_all(data)?;
            own_folder(data, FOLDER)?
        }
        Shelf::Program => {
            let folder = host.beside.clone().ok_or(ErrorKind::NotFound)?;
            let held = hold(&folder)?;
            (folder, held)
        }
    };
    let path = folder.join(format!("{name}{EXTENSION}"));
    if !overwrite {
        // Prázdny súbor drží miesto: medzi otázkou „je tam?“ a zápisom ho nikto iný nezaloží.
        match File::create_new(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(false),
            result => drop(result?),
        }
    }
    let done = replace(&path, text);
    if done.is_err() && !overwrite {
        let _ = fs::remove_file(&path);
    }
    done.map(|()| true)
}
