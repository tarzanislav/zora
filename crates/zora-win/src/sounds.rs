//! Zvuková schéma a zvuky udalostí prihláseného konta.
//!
//! Microsoft tieto zápisy neopisuje, odčítané sú z okna Zvuk vo Windows 11. Zapisuje sa iba do
//! kľúčov, ktoré už existujú, a zvukové súbory sa neotvárajú.

use windows_sys::Win32::System::Registry::{
    KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE,
};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::sounds::Sounds;
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::registry::{self, Key, decode, encode};

const LABELS: &str = r"AppEvents\EventLabels";
const SCHEMES: &str = r"AppEvents\Schemes";

/// Najdlhší údaj v bajtoch; dlhší zvuk jadro aj tak odmietne.
const MAX_DATA: u32 = 4 * 1024;

fn sound_key(program: &str, event: &str) -> String {
    format!(r"{SCHEMES}\Apps\{program}\{event}\.Current")
}

/// Udalosti, ktoré okno Zvuk neukazuje, schéma nemení: budíky, zvonenie hovorov a prihlásenie.
fn is_outside_schemes(event: &str) -> Result<bool, SystemError> {
    let key = format!(r"{LABELS}\{event}");
    let data = registry::read(Hive::CurrentUser, &key, "ExcludeFromCPL")?;
    Ok(!matches!(data, None | Some(RegistryData::Dword(0))))
}

fn data(key: &Key) -> Result<Option<RegistryData>, SystemError> {
    let Some((kind, bytes)) = key.get("", MAX_DATA)? else {
        return Ok(None);
    };
    let data = decode(kind, &bytes).ok_or(SystemError::UnexpectedType)?;
    Ok(Some(data))
}

pub(crate) fn read() -> Result<Reading, SystemError> {
    let list = |key: &str| -> Result<Vec<String>, SystemError> {
        let key = Key::open(Hive::CurrentUser, key, KEY_ENUMERATE_SUB_KEYS)?;
        key.map_or_else(|| Ok(Vec::new()), |key| key.names())
    };
    let Some(schemes) = Key::open(Hive::CurrentUser, SCHEMES, KEY_QUERY_VALUE)? else {
        return Ok(Reading::Absent("konto nemá zvukové schémy".to_owned()));
    };
    let mut sounds = Sounds {
        scheme: data(&schemes)?,
        programs: Default::default(),
    };
    for program in list(&format!(r"{SCHEMES}\Apps"))? {
        for event in list(&format!(r"{SCHEMES}\Apps\{program}"))? {
            let key = sound_key(&program, &event);
            let Some(key) = Key::open(Hive::CurrentUser, &key, KEY_QUERY_VALUE)? else {
                continue;
            };
            if let (Some(sound), false) = (data(&key)?, is_outside_schemes(&event)?) {
                let events = sounds.programs.entry(program.clone()).or_default();
                events.insert(event, sound);
            }
        }
    }
    Ok(Reading::Found(State::Sounds(sounds)))
}

/// Zapíše uvedené udalosti a schému. Názvy pred zápisom overilo jadro.
pub(crate) fn write(sounds: &Sounds) -> Result<(), SystemError> {
    let open = |key: &str| {
        Key::open(Hive::CurrentUser, key, KEY_SET_VALUE)?
            .ok_or_else(|| SystemError::Other("zvuk medzitým z Windows zmizol".to_owned()))
    };
    let set = |key: &Key, data| {
        let (kind, bytes) = encode(data)?;
        key.set("", kind, &bytes)
    };
    for (program, events) in &sounds.programs {
        for (event, sound) in events {
            set(&open(&sound_key(program, event))?, sound)?;
        }
    }
    let schemes = open(SCHEMES)?;
    match &sounds.scheme {
        Some(scheme) => set(&schemes, scheme),
        None => schemes.delete(""),
    }
}
