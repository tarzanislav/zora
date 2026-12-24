//! Protokol SMB 1 a voľby napájania, ktoré sa netýkajú každého počítača.

use std::collections::BTreeSet;

use zora_core::apply::Outcome;
use zora_core::catalog::{Operation, Scope};
use zora_core::describe::Words;
use zora_core::plan::{NotApplicable, Status, plan};
use zora_core::record::Record;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::smb1::Part;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::memory::Memory;
use crate::{BALANCED, find, outcome, places, power, real_catalog, smb1, undo};

const SMB1: &str = "pocitac.bez-smb1";
const POWER: [&str; 3] = [
    "pocitac.wifi-naplno",
    "pocitac.usb-bez-uspavania",
    "pocitac.pci-bez-uspory",
];

/// Kto mal iba prístup k starým zariadeniam, tomu sa pri vrátení nesmie zapnúť aj zdieľanie.
#[test]
fn only_the_parts_that_were_on_come_back() {
    let catalog = real_catalog();
    let original = smb1(&[Part::Protocol, Part::Client]);
    let mut system = Memory::new(vec![(Place::Smb1, original.clone())]);
    let (result, record) = outcome(&mut system, find(&catalog, SMB1));
    assert_eq!(result, Outcome::Changed);
    assert_eq!(system.get(&Place::Smb1), Some(&smb1(&[])));
    let record = Record::from_json(&record.to_json().unwrap()).unwrap();
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored]
    );
    assert_eq!(system.get(&Place::Smb1), Some(&original));

    // Podvrhnutý záznam nesmie tvrdiť, že ZORA protokol zapla.
    let mut forged = record;
    forged.entries[0].changes[0].applied = smb1(&Part::ALL);
    let outcomes = undo(&mut system, &catalog, &forged);
    assert!(matches!(outcomes[..], [RevertOutcome::Rejected(_)]));
}

#[test]
fn state_of_the_protocol_is_readable() {
    let system = &Memory::new(Vec::new());
    let words = Words {
        catalog: &[],
        system,
    };
    for (parts, text) in [
        (&Part::ALL[..], "zapnutý v oboch smeroch"),
        (
            &[Part::Protocol, Part::Client],
            "zapnutý na prístup k iným zariadeniam",
        ),
        (
            &[Part::Protocol, Part::Server],
            "zapnutý na prístup k tomuto počítaču",
        ),
        (&[Part::Protocol], "zapnutý, ale bez použitia"),
    ] {
        let told = words.describe(&Place::Smb1, &smb1(parts), &smb1(&[]));
        assert_eq!(told, [format!("protokol SMB 1: {text} → vypnutý")]);
    }
    let names: BTreeSet<_> = Part::ALL.iter().map(|part| part.name()).collect();
    assert!(names.len() == 4 && names.iter().all(|name| name.starts_with("SMB1Protocol")));
}

/// Počítač, ktorému niečo chýba.
struct Without(Memory, Option<&'static str>);

impl System for Without {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.0.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.0.read(place)
    }

    fn obstacle(&self, _: &Place) -> Option<String> {
        self.1.map(ToOwned::to_owned)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.0.write(place, state)
    }
}

/// Bez karty Wi-Fi sa nemení nič. Čo sa zmenilo, kým v počítači bola, sa však vráti.
#[test]
fn setting_without_its_part_is_left_out_but_still_returns() {
    let catalog = real_catalog();
    let setting = find(&catalog, POWER[0]);
    let place = places(setting).remove(0);
    let original = power(&[(BALANCED, 2, Some(3))]);
    let mut system = Memory::new(vec![(place.clone(), original.clone())]);
    let (_, record) = outcome(&mut system, setting);
    let missing = "počítač nemá Wi-Fi";
    let mut system = Without(system, Some(missing));
    let results = revert(&mut system, Scope::Computer, &catalog, &record, &mut |_| {});
    assert_eq!(results[0].outcome, RevertOutcome::Restored);
    assert_eq!(system.0.get(&place), Some(&original));
    let status = |system: &Without| plan(system, [setting]).remove(0).status;
    let absent = NotApplicable::Absent(missing.to_owned());
    assert_eq!(status(&system), Status::NotApplicable(absent));
    system.1 = None;
    assert!(matches!(status(&system), Status::Change(_)));
}

#[test]
fn new_power_settings_never_touch_the_battery() {
    let catalog = real_catalog();
    for id in POWER {
        let setting = find(&catalog, id);
        let [Operation::Power(operation)] = &setting.operations[..] else {
            panic!("{id}");
        };
        assert_eq!((operation.ac, operation.dc), (Some(0), None), "{id}");
        let place = places(setting).remove(0);
        let mut system = Memory::new(vec![(place.clone(), power(&[(BALANCED, 1, Some(1))]))]);
        let words = |system: &Memory, from: &State, to: &State| {
            let catalog = &catalog[..];
            Words { catalog, system }.describe(&place, from, to)
        };
        let (_, record) = outcome(&mut system, setting);
        assert_eq!(system.get(&place), Some(&power(&[(BALANCED, 0, Some(1))])));
        let change = &record.entries[0].changes[0];
        let told = words(&system, &change.original, &change.applied);
        assert!(
            told.len() == 1 && told[0].contains(" v sieti: "),
            "{told:?}"
        );
        assert!(!told[0].contains(['0', '1']), "{told:?}");
    }
}
