//! Bez zvukov: vlastná schéma človeka sa nesmie stratiť a záznamu sa neverí.

use std::collections::BTreeMap;

use zora_core::apply::Outcome;
use zora_core::catalog::{RegistryData, Scope, Setting, embedded};
use zora_core::describe::Words;
use zora_core::plan::{Status, plan};
use zora_core::record::Record;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::sounds::Sounds;
use zora_core::state::{Place, State};

use crate::memory::{Fault, Memory};
use crate::{find, outcome, undo};

const SILENCE: &str = "konto.bez-zvukov";

fn text(text: &str) -> RegistryData {
    RegistryData::String(text.to_owned())
}

/// Konto s dvoma programami, každý má jednu udalosť.
pub fn sounds(scheme: Option<&str>, [windows, other]: [&str; 2]) -> State {
    let program = |name: &str, event: &str, sound: &str| {
        let events = BTreeMap::from([(event.to_owned(), text(sound))]);
        (name.to_owned(), events)
    };
    State::Sounds(Sounds {
        scheme: scheme.map(text),
        programs: BTreeMap::from([
            program(".Default", "SystemHand", windows),
            program("Prehliadač", "Stiahnuté", other),
        ]),
    })
}

/// Upraví zvuky, ktoré vyrobila funkcia [`sounds`].
fn edit(state: &State, change: impl FnOnce(&mut Sounds)) -> State {
    let State::Sounds(mut sounds) = state.clone() else {
        panic!("{state:?}")
    };
    change(&mut sounds);
    State::Sounds(sounds)
}

fn events<'a>(sounds: &'a mut Sounds, program: &str) -> &'a mut BTreeMap<String, RegistryData> {
    sounds.programs.get_mut(program).unwrap()
}

fn catalog() -> Vec<Setting> {
    embedded().unwrap().settings
}

fn account(state: &State) -> Memory {
    Memory::new(vec![(Place::Sounds, state.clone())])
}

#[test]
fn own_sounds_come_back_with_their_types() {
    let catalog = catalog();
    let expand = RegistryData::ExpandString(r"%SystemRoot%\media\a.wav".to_owned());
    for scheme in [Some(".Default"), Some(".Modified"), Some("Moja 0"), None] {
        let before = edit(&sounds(scheme, ["", r"moje\zvuk.wav"]), |sounds| {
            events(sounds, ".Default").insert("SystemAsterisk".to_owned(), expand.clone());
        });
        let mut system = account(&before);
        let (done, record) = outcome(&mut system, find(&catalog, SILENCE));
        assert_eq!(done, Outcome::Changed);
        let State::Sounds(now) = system.get(&Place::Sounds).unwrap() else {
            panic!("zvuky zmizli")
        };
        assert_eq!(now.scheme, Some(text(".None")));
        let all = now.programs.values().flat_map(BTreeMap::values);
        assert!(all.clone().count() == 3 && all.clone().all(|sound| *sound == text("")));
        // V zázname sú iba udalosti, ktoré sa menili.
        let State::Sounds(kept) = &record.entries[0].changes[0].original else {
            panic!("v zázname nie sú zvuky")
        };
        assert_eq!(kept.programs[".Default"].len(), 1);

        let record = Record::from_json(&record.to_json().unwrap()).unwrap();
        assert_eq!(
            undo(&mut system, &catalog, &record),
            [RevertOutcome::Restored]
        );
        assert_eq!(system.get(&Place::Sounds), Some(&before));
    }
}

#[test]
fn list_of_changes_has_one_plain_line() {
    let catalog = catalog();
    let words = Words {
        catalog: &catalog,
        system: &Memory::new(Vec::new()),
    };
    let silent = sounds(Some(".None"), ["", ""]);
    for (scheme, name) in [
        (Some(".Default"), "schéma Windows"),
        (Some(".Modified"), "upravená schéma"),
        (Some("Moja 0"), "vlastná schéma"),
        (
            Some(".None"),
            "bez zvukov, niektoré programy však zvuk majú",
        ),
        (None, "neurčená schéma"),
    ] {
        let from = sounds(scheme, ["a.wav", "b.wav"]);
        assert_eq!(
            words.describe(&Place::Sounds, &from, &silent),
            [format!("zvuky Windows: {name} → bez zvukov")]
        );
    }
}

#[test]
fn missing_or_unusual_sounds_change_nothing() {
    let catalog = catalog();
    let setting = find(&catalog, SILENCE);
    let mut empty = Memory::new(Vec::new());
    assert!(matches!(
        outcome(&mut empty, setting).0,
        Outcome::NotApplicable(_)
    ));
    let start = sounds(Some(".Default"), ["a.wav", ""]);
    let strange = [
        edit(&start, |s| s.scheme = Some(RegistryData::Dword(1))),
        edit(&start, |s| {
            events(s, ".Default").insert("Udalosť".to_owned(), RegistryData::Dword(1));
        }),
        edit(&start, |s| {
            events(s, ".Default").insert("Udalosť".to_owned(), text(&"a".repeat(2000)));
        }),
    ];
    for state in strange {
        let mut system = account(&state);
        assert!(matches!(
            outcome(&mut system, setting).0,
            Outcome::Unknown(_)
        ));
        assert_eq!(system.writes(), 0);
    }
}

#[test]
fn failed_or_interrupted_write_is_put_back() {
    let catalog = catalog();
    let setting = find(&catalog, SILENCE);
    let before = sounds(Some("Moja 0"), ["a.wav", "b.wav"]);
    for fault in [
        Fault::BreakFirstWrite,
        Fault::IgnoreWrites,
        Fault::DenyWritesAfter(0),
    ] {
        let mut system = account(&before).with_fault(&Place::Sounds, fault);
        let (done, record) = outcome(&mut system, setting);
        assert!(matches!(done, Outcome::Failed { restored: true, .. }));
        assert!(record.entries.is_empty());
        assert_eq!(system.get(&Place::Sounds), Some(&before));
    }
    // Pád uprostred: zvuky sú už tiché, schéma ešte pôvodná.
    let mut system = account(&before);
    let (_, record) = outcome(&mut system, setting);
    system.set(&Place::Sounds, sounds(Some("Moja 0"), ["", "b.wav"]));
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored]
    );
    assert_eq!(system.get(&Place::Sounds), Some(&before));
}

#[test]
fn later_choice_of_the_person_stays() {
    let catalog = catalog();
    let before = sounds(Some(".Default"), ["a.wav", "b.wav"]);
    for later in [
        sounds(Some("Moja 0"), ["", ""]),
        sounds(Some(".None"), ["", "c.wav"]),
    ] {
        let mut system = account(&before);
        let (_, record) = outcome(&mut system, find(&catalog, SILENCE));
        system.set(&Place::Sounds, later.clone());
        let undone = undo(&mut system, &catalog, &record);
        assert!(matches!(undone[..], [RevertOutcome::ChangedByOther { .. }]));
        assert_eq!(system.get(&Place::Sounds), Some(&later));
    }
}

#[test]
fn program_added_or_removed_later_does_not_matter() {
    let catalog = catalog();
    let before = sounds(Some(".Default"), ["a.wav", "b.wav"]);
    let mut system = account(&before);
    let (_, record) = outcome(&mut system, find(&catalog, SILENCE));
    let now = |sounds: &mut Sounds| {
        let events = sounds.programs.remove("Prehliadač").unwrap();
        sounds.programs.insert("Nový".to_owned(), events);
        self::events(sounds, "Nový").insert("Udalosť".to_owned(), text("n.wav"));
    };
    let state = edit(system.get(&Place::Sounds).unwrap(), now);
    system.set(&Place::Sounds, state);
    let silent = plan(&system, [find(&catalog, SILENCE)]).remove(0).status;
    assert!(matches!(silent, Status::Change(_)), "nový program zvuk má");
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored]
    );
    let expected = edit(&before, |sounds| {
        now(sounds);
        events(sounds, "Nový").insert("Stiahnuté".to_owned(), text(""));
    });
    assert_eq!(system.get(&Place::Sounds), Some(&expected));
}

#[test]
fn forged_record_is_refused() {
    let catalog = catalog();
    let before = sounds(Some(".Default"), ["a.wav", "b.wav"]);
    let mut system = account(&before);
    let (_, record) = outcome(&mut system, find(&catalog, SILENCE));
    let state = system.get(&Place::Sounds).unwrap().clone();
    let writes = system.writes();
    let mut refused = |original: &dyn Fn(&mut Sounds), applied: &dyn Fn(&mut Sounds)| {
        let mut forged = record.clone();
        let change = &mut forged.entries[0].changes[0];
        change.original = edit(&change.original, original);
        change.applied = edit(&change.applied, applied);
        let undone = undo(&mut system, &catalog, &forged);
        assert!(matches!(undone[..], [RevertOutcome::Rejected(_)]));
        assert_eq!(system.writes(), writes);
    };
    // názov, ktorý by ukázal na iný kľúč, je priveľký alebo nemožný, v oboch stavoch rovnaký
    let long = "a".repeat(256);
    for name in ["", r"a\b", r"..\..\Software", "a\0b", "a\nb", &long] {
        let program = |s: &mut Sounds| {
            let events = s.programs.remove(".Default").unwrap();
            s.programs.insert(name.to_owned(), events);
        };
        refused(&program, &program);
        let event = |s: &mut Sounds| {
            let sound = events(s, ".Default").remove("SystemHand").unwrap();
            events(s, ".Default").insert(name.to_owned(), sound);
        };
        refused(&event, &event);
    }
    let many = |s: &mut Sounds| {
        let sound = s.programs[".Default"]["SystemHand"].clone();
        events(s, ".Default").extend((0..1025).map(|i| (i.to_string(), sound.clone())));
    };
    refused(&many, &many);
    let many = |s: &mut Sounds| {
        let events = s.programs[".Default"].clone();
        s.programs
            .extend((0..1025).map(|i| (i.to_string(), events.clone())));
    };
    refused(&many, &many);
    // údaje, ktoré zvukom nie sú
    for sound in [
        RegistryData::Dword(1),
        text("a\0b"),
        text(&"a".repeat(1025)),
    ] {
        let put = |s: &mut Sounds| {
            events(s, ".Default").insert("SystemHand".to_owned(), sound.clone());
        };
        refused(&put, &|_| {});
        refused(&|s| s.scheme = Some(sound.clone()), &|_| {});
    }
    // ZORA nastavuje iba ticho a oba stavy majú rovnaké udalosti
    let loud = |s: &mut Sounds| {
        events(s, ".Default").insert("SystemHand".to_owned(), text("x.wav"));
    };
    refused(&|_| {}, &loud);
    refused(&|_| {}, &|s| s.scheme = Some(text("Moja 0")));
    refused(&|_| {}, &|s| s.scheme = None);
    let extra = |s: &mut Sounds| {
        events(s, ".Default").insert("Navyše".to_owned(), text(""));
    };
    refused(&extra, &|_| {});
    refused(&|_| {}, &extra);

    // zvuky konta skrytá časť s právami správcu nemení, ani keď je záznam v poriadku
    let results = revert(&mut system, Scope::Computer, &catalog, &record, &mut |_| {});
    assert!(matches!(results[0].outcome, RevertOutcome::Rejected(_)));
    assert_eq!(system.get(&Place::Sounds), Some(&state));
}
