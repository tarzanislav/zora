//! Vypnutie programu po štarte a zákaz behu na pozadí: presné bajty, vrátenie a zásah niekoho iného.

use zora_core::apply::Outcome;
use zora_core::background::Background;
use zora_core::catalog::Setting;
use zora_core::choice::choose;
use zora_core::plan::{NotApplicable, Status, plan};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::startup::{Item, Mark, Program};
use zora_core::state::{Place, State};

use crate::memory::Memory;
use crate::{outcome, undo};

fn item(id: &str) -> Item {
    Item::parse(id).unwrap()
}

fn setting(id: &str) -> Setting {
    let program = Program {
        item: item(id),
        on: true,
        command: r"C:\Program Files\X\x.exe".to_owned(),
        installed: true,
        title: None,
        maker: None,
    };
    program.setting()
}

fn state(bytes: Option<[u8; 12]>) -> State {
    State::Startup(Mark::read(bytes.as_ref().map(<[u8; 12]>::as_slice)).unwrap())
}

fn bytes(system: &Memory, id: &str) -> Option<Vec<u8>> {
    match system.get(&Place::Startup(item(id))) {
        Some(State::Startup(mark)) => mark.bytes().map(<[u8]>::to_vec),
        other => panic!("{other:?}"),
    }
}

const ID: &str = "pocitac.run:Vymyslený";

#[test]
fn switched_off_program_returns_to_the_very_same_bytes() {
    let setting = setting(ID);
    for original in [
        None,
        Some([2; 12]),
        Some([0; 12]),
        Some([6, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]),
    ] {
        let place = Place::Startup(item(ID));
        let mut system = Memory::new(vec![(place, state(original))]);
        let (done, record) = outcome(&mut system, &setting);
        assert_eq!(done, Outcome::Changed);
        let now = bytes(&system, ID).unwrap();
        assert_eq!((now.len(), &now[..4]), (12, &[3, 0, 0, 0][..]));
        let record = Record::from_json(&record.to_json().unwrap()).unwrap();
        // V katalógu taká voľba nikdy nie je, na vrátenie stačí záznam.
        assert_eq!(undo(&mut system, &[], &record), [RevertOutcome::Restored]);
        assert_eq!(bytes(&system, ID), original.map(Vec::from));
    }
    // Čo už vypnuté je, sa neprepíše ani novým časom.
    for first in [1, 3, 5, 7] {
        let place = Place::Startup(item(ID));
        let mut system = Memory::new(vec![(place, state(Some([first; 12])))]);
        assert_eq!(outcome(&mut system, &setting).0, Outcome::AlreadySet);
        assert_eq!(system.writes(), 0);
    }
}

#[test]
fn only_the_meaning_decides_after_somebody_else() {
    let setting = setting(ID);
    let place = Place::Startup(item(ID));
    let start = || {
        let mut system = Memory::new(vec![(place.clone(), state(None))]);
        let record = outcome(&mut system, &setting).1;
        (system, record)
    };
    // Správca úloh prepísal poznámku, vypnuté však ostalo vypnuté.
    let (mut system, record) = start();
    system.set(&place, state(Some([1; 12])));
    assert_eq!(undo(&mut system, &[], &record), [RevertOutcome::Restored]);
    // Človek ho zapol sám.
    let (mut system, record) = start();
    system.set(&place, state(Some([2; 12])));
    let writes = system.writes();
    assert_eq!(
        undo(&mut system, &[], &record),
        [RevertOutcome::AlreadyOriginal]
    );
    assert_eq!(system.writes(), writes);
    // Program medzitým odinštaloval.
    let (mut system, record) = start();
    system.remove(&place);
    assert!(matches!(
        undo(&mut system, &[], &record)[..],
        [RevertOutcome::Absent(_)]
    ));
}

#[test]
fn bare_name_is_never_enough_to_switch_off() {
    let place = Place::Startup(item(ID));
    let system = Memory::new(vec![(place, state(None))]);
    let choice = zora_core::choice::Choice {
        id: ID.to_owned(),
        text: None,
    };
    let chosen = choose(&system, &[], &[choice]).unwrap();
    let item = plan(&system, &chosen).remove(0);
    assert!(matches!(
        item.status,
        Status::NotApplicable(NotApplicable::Absent(_))
    ));
    assert_eq!(system.reads(), 0);
}

#[test]
fn forged_record_cannot_write_anything_else() {
    let setting = setting(ID);
    let place = Place::Startup(item(ID));
    let mut system = Memory::new(vec![(place, state(None))]);
    let text = outcome(&mut system, &setting).1.to_json().unwrap();
    let writes = system.writes();
    let compact: serde_json::Value = serde_json::from_str(&text).unwrap();
    let compact = compact.to_string();
    let off = compact.split_once(r#""applied":"#).unwrap().1;
    let off = off.split_once('}').unwrap().0;
    for (from, to) in [
        // iná položka, než o ktorej hovorí označenie
        (
            r#""place":{"startup":"pocitac.run:Vymyslený"}"#,
            r#""place":{"startup":"pocitac.run:Iný"}"#,
        ),
        // ZORA by vraj zapínala
        (off, r#"{"startup":null"#),
        (
            r#""original":{"startup":null}"#,
            r#""original":{"switch":true}"#,
        ),
    ] {
        assert!(compact.contains(from), "{compact}");
        let record = Record::from_json(&compact.replace(from, to)).unwrap();
        assert!(
            matches!(
                undo(&mut system, &[], &record)[..],
                [RevertOutcome::Rejected(_)]
            ),
            "{to}"
        );
    }
    for (from, to) in [
        (
            r#""original":{"startup":null}"#,
            r#""original":{"startup":[2,0,0]}"#,
        ),
        (
            r#""original":{"startup":null}"#,
            r#""original":{"startup":"C:\\x.exe"}"#,
        ),
        (
            r#"{"startup":"pocitac.run:Vymyslený"}"#,
            r#"{"startup":"HKLM\\Run:X"}"#,
        ),
    ] {
        assert!(
            Record::from_json(&compact.replace(from, to)).is_err(),
            "{to}"
        );
    }
    assert_eq!(system.writes(), writes);
}

#[test]
fn background_returns_to_exact_values_or_to_nothing() {
    let catalog = zora_core::catalog::embedded().unwrap().settings;
    let setting = catalog.iter().find(|s| s.group == "pozadie").unwrap();
    let place = setting.operations[0].place().unwrap();
    for original in [
        None,
        Some([Some(0); 5]),
        Some([Some(0), None, Some(0), Some(1), None]),
    ] {
        let first = State::BackgroundApp(Background(original));
        let mut system = Memory::new(vec![(place.clone(), first)]);
        let values = |system: &Memory| match system.get(&place) {
            Some(State::BackgroundApp(now)) => now.0,
            other => panic!("{other:?}"),
        };
        let (done, record) = outcome(&mut system, setting);
        assert_eq!(
            (done, values(&system)),
            (Outcome::Changed, Background::NEVER.0)
        );
        let record = Record::from_json(&record.to_json().unwrap()).unwrap();
        // Človek medzitým v Nastaveniach zvolil „Vždy“, ak to nebol už pôvodný stav.
        let always = State::BackgroundApp(Background(Some([Some(0), None, None, Some(1), None])));
        let mut other = Memory::new(vec![(place.clone(), always)]);
        let expected = matches!(original, Some([_, _, _, Some(1), _]));
        let result = undo(&mut other, &catalog, &record).remove(0);
        assert_eq!(
            result == RevertOutcome::AlreadyOriginal,
            expected,
            "{result:?}"
        );
        assert_eq!(other.writes(), 0);

        assert_eq!(
            undo(&mut system, &catalog, &record),
            [RevertOutcome::Restored]
        );
        assert_eq!(values(&system), original);
    }
    // Aplikácia, ktorú konto nemá, sa voľby netýka.
    assert!(matches!(
        outcome(&mut Memory::new(Vec::new()), setting).0,
        Outcome::NotApplicable(_)
    ));
}
