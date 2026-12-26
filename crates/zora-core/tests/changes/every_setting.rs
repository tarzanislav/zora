//! Vlastnosti, ktoré musí spĺňať každá voľba skutočného katalógu. Nová voľba sa skúša sama.

use zora_core::apply::Outcome;
use zora_core::background::Background;
use zora_core::catalog::{Operation, RegistryData, ServiceStart, Setting, SpecialOperation};
use zora_core::drive::{Connection, Login};
use zora_core::names::{Name, Named};
use zora_core::plan::{Status, plan};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::smb1::Part;
use zora_core::state::{Place, State, TimeZoneState};

use crate::memory::Memory;
use crate::sounds::sounds;
use crate::{browsers, drive};
use crate::{
    BALANCED, SAVER, outcome, places, power, protection, real_catalog, run, service, smb1, undo,
};

/// Východiská jedného miesta; prvé je vždy už nastavený stav.
fn starts(operation: &Operation) -> Vec<State> {
    let zone = |id: &str, automatic_daylight_saving| {
        State::TimeZone(TimeZoneState {
            id: id.to_owned(),
            automatic_daylight_saving,
        })
    };
    match operation {
        Operation::Registry(r) | Operation::Policy(r) => {
            let mut states = vec![State::Registry(Some(r.data.clone())), State::Registry(None)];
            states.extend(match &r.data {
                RegistryData::Dword(n) => [n ^ 1, u32::MAX].map(dword).to_vec(),
                RegistryData::String(_) => vec![browsers::text("iné")],
                other => panic!("pridaj východiská pre {other:?}"),
            });
            states
        }
        Operation::Service(s) => vec![
            service(s.start, false),
            service(ServiceStart::Automatic, true),
            service(ServiceStart::AutomaticDelayed, true),
            service(ServiceStart::Manual, false),
        ],
        Operation::Power(p) => {
            let (ac, dc) = (p.ac.unwrap_or(77), p.dc.or(Some(88)));
            vec![
                power(&[(BALANCED, ac, dc), (SAVER, ac, dc)]),
                power(&[(BALANCED, 600, Some(300)), (SAVER, 120, Some(60))]),
                power(&[(BALANCED, ac, dc), (SAVER, 5, dc)]),
                // počítač bez batérie
                power(&[(BALANCED, 600, None), (SAVER, ac, None)]),
            ]
        }
        Operation::TimeZone(z) => vec![
            zone(&z.id, true),
            zone(&z.id, false),
            zone("UTC", true),
            zone("Tokyo Standard Time", false),
        ],
        Operation::SystemParameter(p) => vec![State::Switch(p.enabled), State::Switch(!p.enabled)],
        Operation::Explorer(e) => vec![State::Switch(e.enabled), State::Switch(!e.enabled)],
        Operation::SoundScheme(_) => vec![
            sounds(Some(".None"), ["", ""]),
            sounds(Some(".Default"), ["C:\\a.wav", ""]),
            sounds(None, ["", ""]),
            sounds(Some(".None"), ["", "nove.wav"]),
        ],
        Operation::StickyKeysShortcut(on) => vec![State::Switch(*on), State::Switch(!on)],
        Operation::Text(_) | Operation::Browser(_) if browsers::is_own(operation) => {
            browsers::starts(operation)
        }
        Operation::Browser(_) => panic!("názov do ďalšieho prehliadača nepatrí"),
        Operation::Text(field) if field.name == Named::Volume => {
            [field.example.as_str(), "", "Môj disk", "a/b\n"]
                .map(|label| State::Label(label.to_owned()))
                .to_vec()
        }
        Operation::Text(field) => {
            let names = [field.example.as_str(), "WORKGROUP", "STARY", "Pôvodný_1"];
            names
                .map(|name| State::Name(Name(name.to_owned())))
                .to_vec()
        }
        // Čo už existuje, sa neprepisuje, iné východisko teda voľba nezmení.
        Operation::NetworkLogin(_) => vec![
            State::NetworkLogin(Some(Login {
                user: drive::example().user.unwrap(),
                by_zora: true,
            })),
            State::NetworkLogin(None),
        ],
        Operation::NetworkDrive(_) => vec![
            State::NetworkDrive(Some(Connection {
                path: drive::example().path,
                remembered: true,
            })),
            State::NetworkDrive(None),
        ],
        Operation::BackgroundApp(_) => vec![
            State::BackgroundApp(Background::NEVER),
            State::BackgroundApp(Background(None)),
            State::BackgroundApp(Background(Some([Some(0), None, Some(0), Some(1), None]))),
        ],
        Operation::Startup(_) => panic!("program po štarte v katalógu nebýva"),
        Operation::Special(SpecialOperation::RestorePoint) => {
            [(true, true), (false, false), (false, true), (true, false)]
                .map(|(on, point)| protection(on, Some(point)))
                .to_vec()
        }
        Operation::Special(SpecialOperation::Smb1Removal) => vec![
            smb1(&[]),
            smb1(&[Part::Protocol, Part::Client]),
            smb1(&Part::ALL),
            smb1(&[Part::Protocol]),
        ],
        Operation::Special(SpecialOperation::SystemProtection) => {
            panic!("zvláštny úkon ešte nemá kód, v katalógu nemá čo robiť")
        }
    }
}

fn dword(n: u32) -> State {
    State::Registry(Some(RegistryData::Dword(n)))
}

/// Počítače, na ktorých sa voľba skúša: všetky miesta v rovnakom východisku aj rôzne zmiešané.
pub fn computers(setting: &Setting) -> Vec<Vec<(Place, State)>> {
    // Čo v prehliadačoch určil niekto iný, to ostáva, pozri `browsers`.
    let keeps_foreign = setting.operations.iter().any(browsers::is_own);
    let choices: Vec<_> = setting
        .operations
        .iter()
        .zip(places(setting))
        .map(|(operation, place)| {
            let mut states = starts(operation);
            states.truncate(if keeps_foreign { 2 } else { states.len() });
            (place, states)
        })
        .collect();
    let mut computers = Vec::new();
    for start in 0..4 {
        for step in 0..4 {
            computers.push(
                choices
                    .iter()
                    .enumerate()
                    .map(|(i, (place, states))| {
                        (
                            place.clone(),
                            states[(start + i * step) % states.len()].clone(),
                        )
                    })
                    // chýbajúca hodnota registra v počítači naozaj nie je
                    .filter(|(_, state)| *state != State::Registry(None))
                    .collect(),
            );
        }
    }
    computers
}

/// Stav všetkých miest nastavenia.
fn snapshot(system: &Memory, setting: &Setting) -> Vec<Option<State>> {
    places(setting)
        .iter()
        .map(|place| system.get(place).cloned())
        .collect()
}

/// Stav, aký má byť po vrátení. Vytvorený bod obnovenia ostáva, iný rozdiel sa nepripúšťa.
pub fn undone(before: &[Option<State>]) -> Vec<Option<State>> {
    let states = before.iter().cloned().map(|state| match state {
        Some(State::RestorePoint(own)) => Some(protection(own.on, Some(true))),
        state => state,
    });
    states.collect()
}

fn for_every_setting_and_computer(check: impl Fn(&[Setting], &Setting, Memory)) {
    let catalog = real_catalog();
    for setting in &catalog {
        for computer in computers(setting) {
            check(&catalog, setting, Memory::new(computer));
        }
    }
}

#[test]
fn first_run_sets_everything_the_catalog_says() {
    for_every_setting_and_computer(|_, setting, mut system| {
        let (first, record) = outcome(&mut system, setting);
        assert!(
            matches!(first, Outcome::Changed | Outcome::AlreadySet),
            "{}: {first:?}",
            setting.id
        );
        assert_eq!(first == Outcome::AlreadySet, record.entries.is_empty());
        for (operation, place) in setting.operations.iter().zip(places(setting)) {
            // Prvé východisko je cieľ katalógu, nezávisle od výpočtu v jadre.
            let now = system.get(&place);
            match (&starts(operation)[0], now) {
                (State::Power(_), Some(State::Power(plans))) => {
                    let Operation::Power(wanted) = operation else {
                        unreachable!()
                    };
                    for values in plans.values() {
                        assert!(wanted.ac.is_none() || values.ac == wanted.ac);
                        assert!(
                            wanted.dc.is_none() || values.dc.is_none() || values.dc == wanted.dc
                        );
                    }
                }
                (goal, now) => assert_eq!(Some(goal), now, "{}", setting.id),
            }
        }
    });
}

#[test]
fn second_run_changes_nothing() {
    for_every_setting_and_computer(|_, setting, mut system| {
        run(&mut system, &[setting]);
        let (before, writes) = (snapshot(&system, setting), system.writes());
        let (second, record) = outcome(&mut system, setting);
        assert_eq!(second, Outcome::AlreadySet, "{}", setting.id);
        assert!(record.entries.is_empty());
        assert_eq!(system.writes(), writes);
        assert_eq!(snapshot(&system, setting), before);
    });
}

#[test]
fn revert_restores_exactly_the_original_state() {
    for_every_setting_and_computer(|catalog, setting, mut system| {
        let original = snapshot(&system, setting);
        let (_, record) = outcome(&mut system, setting);
        // Vracia sa zo záznamu, ktorý prešiel cez súbor.
        let record = Record::from_json(&record.to_json().unwrap()).unwrap();
        let outcomes = undo(&mut system, catalog, &record);
        // Pri zapnutej ochrane pribudol iba bod a ten ostáva.
        let expected =
            if setting.is_restore_point() && original == [Some(protection(true, Some(false)))] {
                RevertOutcome::AlreadyOriginal
            } else {
                RevertOutcome::Restored
            };
        assert!(
            outcomes.iter().all(|o| *o == expected),
            "{}: {outcomes:?}",
            setting.id
        );
        assert_eq!(
            snapshot(&system, setting),
            undone(&original),
            "{}",
            setting.id
        );

        // Druhé vrátenie už nič nerobí.
        let writes = system.writes();
        let again = undo(&mut system, catalog, &record);
        assert!(again.iter().all(|o| *o == RevertOutcome::AlreadyOriginal));
        assert_eq!(system.writes(), writes);
    });
}

#[test]
fn plan_never_writes_and_tells_what_will_happen() {
    for_every_setting_and_computer(|_, setting, mut system| {
        let before = snapshot(&system, setting);
        let status = plan(&system, [setting]).remove(0).status;
        assert_eq!(system.writes(), 0);
        assert!(system.reads() > 0);
        assert_eq!(snapshot(&system, setting), before);

        let (outcome, record) = outcome(&mut system, setting);
        match status {
            Status::Change(changes) => {
                assert_eq!(outcome, Outcome::Changed);
                assert_eq!(record.entries[0].changes, changes);
            }
            other => {
                assert_eq!(other, Status::AlreadySet);
                assert_eq!(outcome, Outcome::AlreadySet);
            }
        }
    });
}

#[test]
fn whole_catalog_at_once_can_be_undone() {
    let catalog = real_catalog();
    let all: Vec<&Setting> = catalog.iter().collect();
    for round in 0..16 {
        let computer = catalog
            .iter()
            .flat_map(|setting| computers(setting).swap_remove(round))
            .collect();
        let mut system = Memory::new(computer);
        let before: Vec<_> = catalog.iter().map(|s| snapshot(&system, s)).collect();
        let (_, record) = run(&mut system, &all);
        undo(&mut system, &catalog, &record);
        let after: Vec<_> = catalog.iter().map(|s| snapshot(&system, s)).collect();
        let before: Vec<_> = before.iter().map(|states| undone(states)).collect();
        assert_eq!(after, before);
    }
}
