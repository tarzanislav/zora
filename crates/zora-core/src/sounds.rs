//! Zvuky udalostí Windows a programov v konte: ktorá schéma je vybraná a čo má ktorá udalosť hrať.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::catalog::RegistryData;
use crate::state::required;

/// Označenie schémy „Bez zvukov“ vo Windows.
const SILENT: &str = ".None";

/// Najviac programov aj udalostí jedného programu; Windows ich má spolu asi 70.
const MAX_ITEMS: usize = 1024;
/// Najdlhší názov kľúča v registri v znakoch UTF-16.
const MAX_KEY: usize = 255;
/// Najdlhšia cesta k zvuku a najdlhšie označenie schémy (v bajtoch).
const MAX_SOUND: usize = 1024;

/// Zvuky konta. Názvy programov a udalostí sú názvy kľúčov registra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sounds {
    /// Označenie vybranej schémy; `None`, keď v registri nie je.
    #[serde(deserialize_with = "required")]
    pub scheme: Option<RegistryData>,
    /// Program → udalosť → čo má hrať. Prázdny text je ticho.
    pub programs: BTreeMap<String, BTreeMap<String, RegistryData>>,
}

impl Sounds {
    /// To isté konto bez zvukov, iba s udalosťami, ktoré dnes niečo hrajú. Zapíše sa to, čo po
    /// výbere schémy „Bez zvukov“ zapíše aj Windows.
    pub(crate) fn silenced(&self) -> Self {
        let silent = RegistryData::String(String::new());
        let quiet = |events: &BTreeMap<String, RegistryData>| -> BTreeMap<_, _> {
            let loud = events.iter().filter(|(_, sound)| !is_silent(sound));
            loud.map(|(event, _)| (event.clone(), silent.clone()))
                .collect()
        };
        let programs = self.programs.iter();
        let programs = programs.map(|(program, events)| (program.clone(), quiet(events)));
        Self {
            scheme: Some(RegistryData::String(SILENT.to_owned())),
            programs: programs.filter(|(_, events)| !events.is_empty()).collect(),
        }
    }

    /// Či je to výsledok [`Self::silenced`], teda schéma bez zvukov a samé ticho.
    pub(crate) fn is_silenced(&self) -> bool {
        self.scheme.as_ref().and_then(text) == Some(SILENT)
            && self
                .programs
                .values()
                .flat_map(BTreeMap::values)
                .all(is_silent)
    }

    /// Ponechá iba udalosti, ktoré má aj `shape`.
    pub(crate) fn retain(&mut self, shape: &Self) {
        self.programs.retain(|program, events| {
            shape.programs.get(program).is_some_and(|shape| {
                events.retain(|event, _| shape.contains_key(event));
                !events.is_empty()
            })
        });
    }

    /// Či je schéma aj každá udalosť buď ako v `original`, alebo ako v `applied`.
    pub(crate) fn is_made_of(&self, original: &Self, applied: &Self) -> bool {
        let sources = [original, applied];
        let sound = |sounds: &'_ Self, program: &str, event: &str| {
            sounds.programs.get(program)?.get(event).cloned()
        };
        sources.iter().any(|s| s.scheme == self.scheme)
            && self.programs.iter().all(|(program, events)| {
                events.iter().all(|(event, now)| {
                    let mut sources = sources.iter();
                    sources.any(|s| sound(s, program, event).as_ref() == Some(now))
                })
            })
    }

    /// Či názvy nemôžu ukázať na iný kľúč a údaje majú tvar, aký majú zvuky.
    pub(crate) fn is_well_formed(&self) -> bool {
        let is_key = |name: &String| {
            (1..=MAX_KEY).contains(&name.encode_utf16().count())
                && !name.contains(|c: char| c == '\\' || c.is_control())
        };
        let is_sound = |sound: &RegistryData| {
            text(sound).is_some_and(|text| text.len() <= MAX_SOUND && !text.contains('\0'))
        };
        self.scheme.as_ref().is_none_or(is_sound)
            && self.programs.len() <= MAX_ITEMS
            && self.programs.iter().all(|(program, events)| {
                is_key(program)
                    && events.len() <= MAX_ITEMS
                    && events.iter().all(|(e, sound)| is_key(e) && is_sound(sound))
            })
    }

    /// Schéma slovami. Označenie vlastnej schémy si vymýšľa Windows, človeku by nič nepovedalo.
    pub(crate) fn name(&self) -> &'static str {
        match self.scheme.as_ref().and_then(text) {
            Some(SILENT) if self.is_silenced() => "bez zvukov",
            Some(SILENT) => "bez zvukov, niektoré programy však zvuk majú",
            Some(".Default") => "schéma Windows",
            Some(".Modified") => "upravená schéma",
            Some(_) => "vlastná schéma",
            None => "neurčená schéma",
        }
    }
}

fn text(data: &RegistryData) -> Option<&str> {
    match data {
        RegistryData::String(text) | RegistryData::ExpandString(text) => Some(text),
        RegistryData::Dword(_) | RegistryData::Qword(_) => None,
    }
}

fn is_silent(sound: &RegistryData) -> bool {
    text(sound) == Some("")
}
