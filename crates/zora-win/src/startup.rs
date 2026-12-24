//! Programy po štarte: čo sa po prihlásení spúšťa a poznámky Windows, ktorými sa to vypína.
//!
//! Microsoft poznámky neopisuje, odčítané sú zo Správcu úloh a z Nastavení vo Windows 11. Položka ani
//! súbor, ktorý spúšťa, sa nemenia. Zapíše sa iba dvanásť bajtov pod názvom položky, ktorá tam je.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::PathBuf;

use windows_sys::Win32::System::Registry::{KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData,
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_RoamingAppData, FOLDERID_Startup,
    FOLDERID_Windows,
};
use zora_core::catalog::{RegistryData, Scope};
use zora_core::startup::{Found, Item, Mark, Program, Source, expand, shortcut};
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::program_file;
use crate::registry::{self, Key};
use crate::security::known_folder;

/// Najdlhší odkaz, aký sa prečíta. Skutočný má niekoľko KB.
const MAX_SHORTCUT: u64 = 64 * 1024;
/// Najdlhší príkaz v bajtoch.
const MAX_COMMAND: u32 = 64 * 1024;

/// Položky konta, počítača alebo oboje. Miesto, ktoré sa nedá prečítať, sa vynechá.
///
/// `details` pridá názov a vydavateľa z údajov súboru. Skrytá časť ich nepotrebuje, súbory programov
/// preto s právami správcu nikdy neotvára.
pub fn list(scopes: &[Scope], details: bool) -> Found {
    let mut all = Found::default();
    let own = |source: &Source| scopes.contains(&source.scope());
    for source in Source::ALL.into_iter().filter(own) {
        if let Ok(found) = look(source, details) {
            all.programs.extend(found.programs);
            all.strange += found.strange;
        }
    }
    all
}

/// Položky na jednom mieste.
pub(crate) fn look(source: Source, details: bool) -> Result<Found, SystemError> {
    let mut found = Found::default();
    for name in names(source)? {
        let Some(item) = Item::new(source, &name) else {
            found.strange += 1;
            continue;
        };
        let mut program = Program {
            on: mark(&item).map_or(true, |mark| mark.is_on()),
            command: command(&item).unwrap_or_default(),
            item,
            installed: false,
            title: None,
            maker: None,
        };
        let file = program.file();
        program.installed = is_installed(&file);
        if details {
            [program.title, program.maker] = program_file::about(&file).unwrap_or_default();
        }
        found.programs.push(program);
    }
    Ok(found)
}

fn names(source: Source) -> Result<Vec<String>, SystemError> {
    if let Some(key) = source.key() {
        let key = Key::open(source.hive(), key, KEY_QUERY_VALUE)?;
        return key.map_or_else(|| Ok(Vec::new()), |key| key.value_names());
    }
    let failed = |error: std::io::Error| SystemError::Other(error.to_string());
    let files = match fs::read_dir(folder(source)?) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        files => files.map_err(failed)?,
    };
    let mut names = Vec::new();
    for file in files {
        let name = file.map_err(failed)?.file_name();
        // Iba vzhľad priečinka, nie program.
        if !name.eq_ignore_ascii_case("desktop.ini") {
            names.push(name.to_string_lossy().into_owned());
        }
    }
    Ok(names)
}

fn folder(source: Source) -> Result<PathBuf, SystemError> {
    known_folder(match source.scope() {
        Scope::Account => &FOLDERID_Startup,
        Scope::Computer => &FOLDERID_CommonStartup,
    })
}

/// Čo položka spúšťa. `item` je z [`names`], takže súbor s týmto názvom v priečinku naozaj je.
fn command(item: &Item) -> Option<String> {
    if let Some(key) = item.source().key() {
        return match registry::read(item.source().hive(), key, item.name()).ok()?? {
            RegistryData::String(text) | RegistryData::ExpandString(text) => {
                Some(expand(&text, variable))
            }
            _ => None,
        };
    }
    let path = folder(item.source()).ok()?.join(item.name());
    let is_shortcut = path
        .extension()
        .is_some_and(|own| own.eq_ignore_ascii_case("lnk"));
    if !is_shortcut {
        return Some(format!("\"{}\"", path.display()));
    }
    let mut bytes = Vec::new();
    let file = File::open(path).ok()?;
    file.take(MAX_SHORTCUT).read_to_end(&mut bytes).ok()?;
    Some(format!("\"{}\"", shortcut(&bytes)?))
}

/// Hodnota premennej, ako ju určil Windows. Prostredie programu si konto vie zmeniť, preto sa nečíta.
fn variable(name: &str) -> Option<String> {
    let id = match name.to_lowercase().as_str() {
        "windir" | "systemroot" => &FOLDERID_Windows,
        "programfiles" | "programw6432" => &FOLDERID_ProgramFiles,
        "programfiles(x86)" => &FOLDERID_ProgramFilesX86,
        "programdata" | "allusersprofile" => &FOLDERID_ProgramData,
        "appdata" => &FOLDERID_RoamingAppData,
        "localappdata" => &FOLDERID_LocalAppData,
        "userprofile" => &FOLDERID_Profile,
        _ => return None,
    };
    let path = known_folder(id).ok()?;
    path.to_str().map(ToOwned::to_owned)
}

/// Či je súbor vo Windows alebo v Program Files, kam programy inštaluje správca.
fn is_installed(path: &str) -> bool {
    let path = path.to_lowercase();
    let inside = |folder: &str| {
        let folder = variable(folder).map(|folder| folder.to_lowercase() + "\\");
        folder.is_some_and(|folder| path.starts_with(&folder))
    };
    !path.contains("..")
        && ["windir", "programfiles", "programfiles(x86)"]
            .into_iter()
            .any(inside)
}

fn mark(item: &Item) -> Result<Mark, SystemError> {
    let source = item.source();
    let note = match Key::open(source.hive(), source.notes(), KEY_QUERY_VALUE)? {
        Some(key) => key.get(item.name(), 64)?,
        None => None,
    };
    let bytes = match &note {
        None => None,
        Some((REG_BINARY, bytes)) => Some(bytes.as_slice()),
        Some(_) => return Err(SystemError::UnexpectedType),
    };
    Mark::read(bytes).ok_or(SystemError::UnexpectedType)
}

pub(crate) fn read(item: &Item) -> Result<Reading, SystemError> {
    let source = item.source();
    let here = match source.key() {
        Some(key) => match Key::open(source.hive(), key, KEY_QUERY_VALUE)? {
            Some(key) => key.get(item.name(), MAX_COMMAND)?.is_some(),
            None => false,
        },
        None => {
            let name = item.name().to_lowercase();
            names(source)?.iter().any(|own| own.to_lowercase() == name)
        }
    };
    if !here {
        let reason = "medzi programami po štarte to už nie je".to_owned();
        return Ok(Reading::Absent(reason));
    }
    Ok(Reading::Found(State::Startup(mark(item)?)))
}

pub(crate) fn write(item: &Item, mark: &Mark) -> Result<(), SystemError> {
    let (hive, notes) = (item.source().hive(), item.source().notes());
    if let Some(bytes) = mark.bytes() {
        Key::create(hive, notes)?
            .0
            .set(item.name(), REG_BINARY, bytes)
    } else if let Some(key) = Key::open(hive, notes, KEY_SET_VALUE)? {
        key.delete(item.name())
    } else {
        Ok(())
    }
}

/// Čo o podpise súboru, ktorý položka spúšťa, hovorí Windows.
pub fn signature(item: &Item) -> &'static str {
    // Z názvu, ktorý medzi položkami nie je, by sa mohla poskladať cudzia cesta.
    let here = matches!(read(item), Ok(Reading::Found(_)));
    let command = here.then(|| command(item)).flatten().unwrap_or_default();
    let program = Program {
        item: item.clone(),
        on: true,
        command,
        installed: false,
        title: None,
        maker: None,
    };
    program_file::signature(&program.file())
}
