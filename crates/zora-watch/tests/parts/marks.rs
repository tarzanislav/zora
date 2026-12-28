//! Odkiaľ zmena pochádza: štyri značky podľa miesta, času a záznamu ZORY.

use std::collections::BTreeMap;

use zora_core::catalog::{Hive, RegistryData, ServiceStart};
use zora_core::record::{Change as Written, Entry, Record};
use zora_core::state::{Place, ServiceState, State};
use zora_watch::compare::{Evidence, Goal, Mark, Own, compare, own};
use zora_watch::snapshot::{Area, Fact, Facts, Snapshot, locate, service};
use zora_watch::text::Cleaner;

fn place(value: &str) -> Place {
    Place::Registry {
        hive: Hive::LocalMachine,
        key: r"SOFTWARE\Policies\Priklad".to_owned(),
        value: value.to_owned(),
    }
}

fn number(number: Option<u32>) -> State {
    State::Registry(number.map(RegistryData::Dword))
}

fn fact(state: State) -> Fact {
    Fact {
        state: Some(state.clone()),
        ..Fact::new("miesto", format!("{state:?}"))
    }
}

fn snapshot(facts: &[(&Place, State)]) -> Snapshot {
    let mut areas: BTreeMap<Area, Facts> = BTreeMap::from([
        (Area::Settings, Facts::new()),
        (Area::Services, Facts::new()),
        (Area::Programs, Facts::new()),
    ]);
    for (place, state) in facts {
        let (area, key) = locate(place).unwrap();
        areas
            .entry(area)
            .or_default()
            .insert(key, fact(state.clone()));
    }
    Snapshot(areas)
}

/// Záznam ZORY: voľba `id` zmenila miesto z `from` na `to`.
fn record(id: &str, place: &Place, from: State, to: State) -> Vec<Own> {
    let mut record = Record::default();
    record.entries.push(Entry {
        setting: id.to_owned(),
        changes: vec![Written {
            place: place.clone(),
            original: from,
            applied: to,
        }],
    });
    own(record)
}

fn marks(
    old: &Snapshot,
    new: &Snapshot,
    before: &[Own],
    after: &[Own],
    installer: bool,
) -> Vec<Mark> {
    let known = |_: Area, key: &str| match key.ends_with("znama") {
        true => vec!["pocitac.znama".to_owned()],
        false => Vec::new(),
    };
    let evidence = Evidence {
        before,
        after,
        installer,
        choices: &known,
    };
    let changes = compare(old, new, &evidence);
    changes.into_iter().map(|change| change.mark).collect()
}

#[test]
fn change_written_by_zora_differs_from_the_same_change_by_somebody_else() {
    let known = place("Znama");
    let old = snapshot(&[(&known, number(None))]);
    let new = snapshot(&[(&known, number(Some(1)))]);
    let written = record("pocitac.znama", &known, number(None), number(Some(1)));
    let outside = [Mark::Outside(vec!["pocitac.znama".to_owned()])];

    assert_eq!(
        marks(&old, &new, &[], &written, false),
        [Mark::Zora("pocitac.znama".to_owned())]
    );
    // Bez záznamu je to to isté miesto a tá istá hodnota, ale nie ZORA.
    assert_eq!(marks(&old, &new, &[], &[], false), outside);
    // Ani keď ho ZORA zapísala, ale niekto ho potom prepísal inak.
    let changed = snapshot(&[(&known, number(Some(7)))]);
    assert_eq!(marks(&old, &changed, &[], &written, false), outside);
    // Vrátené: záznam zmizol a je tam pôvodná hodnota.
    assert_eq!(
        marks(&new, &old, &written, &[], false),
        [Mark::Returned("pocitac.znama".to_owned())]
    );
    assert_eq!(marks(&new, &changed, &written, &[], false), outside);
}

#[test]
fn installer_of_zora_explains_only_places_the_catalog_does_not_know() {
    let (known, other) = (place("Znama"), place("Cudzia"));
    let old = snapshot(&[(&known, number(None)), (&other, number(None))]);
    let new = snapshot(&[(&known, number(Some(1))), (&other, number(Some(1)))]);
    let outside = Mark::Outside(vec!["pocitac.znama".to_owned()]);
    assert_eq!(
        marks(&old, &new, &[], &[], true),
        [Mark::Installer, outside.clone()]
    );
    assert_eq!(
        marks(&old, &new, &[], &[], false),
        [Mark::Outside(Vec::new()), outside]
    );
    assert_eq!(Mark::Outside(Vec::new()).text(), "mimo ZORY");
}

#[test]
fn only_the_part_that_zora_changes_is_compared() {
    let spooler = Place::Service("Spooler".to_owned());
    let state = |start, running| State::Service(ServiceState { start, running });
    let old = snapshot(&[(&spooler, state(ServiceStart::Automatic, Some(true)))]);
    // ZORA zmenila iba spôsob spúšťania; či služba beží, nesľubuje.
    let written = record(
        "pocitac.sluzba",
        &spooler,
        state(ServiceStart::Automatic, None),
        state(ServiceStart::Disabled, None),
    );
    let new = snapshot(&[(&spooler, state(ServiceStart::Disabled, Some(true)))]);
    assert_eq!(
        marks(&old, &new, &[], &written, false),
        [Mark::Zora("pocitac.sluzba".to_owned())]
    );
}

#[test]
fn added_and_removed_items_have_their_marks() {
    let own = |after, before| Own {
        choice: "program.x".to_owned(),
        place: Some((Area::Programs, r"hklm\x".to_owned())),
        after,
        before,
    };
    let installed = [own(Goal::Present, Goal::Gone)];
    let without = snapshot(&[]);
    let mut with = snapshot(&[]);
    let programs = with.0.get_mut(&Area::Programs).unwrap();
    programs.insert(r"hklm\x".to_owned(), Fact::new("program X", "1.0"));
    let zora = Mark::Zora("program.x".to_owned());
    assert_eq!(marks(&without, &with, &[], &installed, true), [zora]);
    let returned = Mark::Returned("program.x".to_owned());
    assert_eq!(marks(&with, &without, &installed, &[], true), [returned]);
    assert_eq!(marks(&without, &with, &[], &[], true), [Mark::Installer]);
}

#[test]
fn what_zora_reported_and_nobody_sees_is_known() {
    let known = place("Znama");
    let written = record("pocitac.znama", &known, number(None), number(Some(1)));
    let point = record(
        "pocitac.bod-obnovenia",
        &Place::RestorePoint,
        number(None),
        number(None),
    );
    let after = [written.clone(), point.clone()].concat();
    let still = snapshot(&[(&known, number(None))]);
    let done = snapshot(&[(&known, number(Some(1)))]);
    let unseen = |before: &[Own], now, doubts: &[Own]| {
        let evidence = Evidence {
            before,
            after: &after,
            installer: false,
            choices: &|_, _| Vec::new(),
        };
        evidence.unseen(now, doubts)
    };
    assert_eq!(unseen(&[], &still, &[]), after);
    assert_eq!(unseen(&[], &done, &[]), point);
    // Čo bolo v zázname už pred touto snímkou, sa skúša znova, iba keď o tom boli pochybnosti.
    assert_eq!(unseen(&after, &still, &[]), []);
    assert_eq!(unseen(&after, &still, &written), written);
    assert_eq!(unseen(&after, &done, &written), []);
}

#[test]
fn area_that_could_not_be_read_makes_no_changes() {
    let known = place("Znama");
    let full = snapshot(&[(&known, number(Some(1)))]);
    assert_eq!(marks(&full, &Snapshot::default(), &[], &[], false), []);
    // Rovnaký text a iný odtlačok je tiež zmena.
    let private = |trace| {
        let fact = Fact {
            trace,
            ..Fact::new("názov počítača", "vlastný")
        };
        let facts = Facts::from([("nazov".to_owned(), fact)]);
        Snapshot(BTreeMap::from([(Area::Settings, facts)]))
    };
    let evidence = Evidence {
        before: &[],
        after: &[],
        installer: false,
        choices: &|_, _| Vec::new(),
    };
    let changes = compare(&private(1), &private(2), &evidence);
    assert_eq!(
        changes[0].text(),
        "[mimo ZORY] názov počítača: vlastný → vlastný (iný obsah)"
    );
}

/// Počet bežiacich služieb sú naozaj bežiace, nie všetky, o ktorých sa vie.
#[test]
fn only_running_services_are_counted_as_running() {
    let mut now = Snapshot::default();
    for (name, running) in [("jedna", true), ("dva", false), ("tri", true)] {
        let facts = service(
            &Cleaner::default(),
            name,
            Some(ServiceStart::Manual),
            running,
        );
        for (area, (key, fact)) in [Area::Services, Area::Running].into_iter().zip(facts) {
            now.0.entry(area).or_default().insert(key, fact);
        }
    }
    assert_eq!(now.counts(), "služby 3, bežiace služby 2");
}
