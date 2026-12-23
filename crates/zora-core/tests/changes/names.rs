//! Voľby s textom, ktorý napíše človek: pravidlá, vrátenie a čakanie na reštart.

use zora_core::apply::Outcome;
use zora_core::catalog::{Edition, Setting, embedded};
use zora_core::choice::{Choice, choose};
use zora_core::names::{Name, Named, before_restart};
use zora_core::plan::{NotApplicable, Status, current, plan};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::state::{Place, State};
use zora_core::system::Windows;

use crate::memory::{Fault, Memory};
use crate::{find, outcome, run, undo};

const GROUP: &str = "pocitac.skupina";
const NAME: &str = "pocitac.nazov";
const LABEL: &str = "pocitac.nazov-disku";

fn named(name: &str) -> State {
    State::Name(Name(name.to_owned()))
}

fn labelled(label: &str) -> State {
    State::Label(label.to_owned())
}

/// Počítač, na ktorom sa ešte nič nezmenilo.
fn computer(name: &str, group: &str) -> Memory {
    let mut system = Memory::new(vec![
        (Place::Workgroup, named(group)),
        (Place::ComputerName, named(name)),
    ]);
    system.active = Some(Name(name.to_owned()));
    system
}

fn pick(system: &Memory, choices: &[(&str, &str)]) -> Result<Vec<Setting>, String> {
    let choices = choices.iter().map(|(id, text)| Choice {
        id: (*id).to_owned(),
        text: Some((*text).to_owned()),
    });
    let catalog = embedded().unwrap().settings;
    choose(system, &catalog, &choices.collect::<Vec<_>>())
}

#[test]
fn text_from_a_person_has_strict_rules() {
    let both = [Named::Workgroup, Named::Computer];
    for good in [
        "A",
        "a1",
        "PC-01",
        "SKUPINA",
        "1A",
        "ABCDEFGHIJKLMNO",
        "a--b",
    ] {
        assert!(both.iter().all(|n| n.check(good).is_ok()), "{good}");
    }
    for (bad, part) in [
        ("", "prázdny"),
        (" ", "Medzera"),
        ("PC 01", "Medzera"),
        (" PC", "Medzera"),
        ("PC ", "Medzera"),
        ("PC\u{a0}1", "ktorý tam byť nemôže"),
        ("PČ", "„Č“"),
        ("ß", "„ß“"),
        ("Ж", "bez diakritiky"),
        ("PC\t", "ktorý tam byť nemôže"),
        ("PC\0", "ktorý tam byť nemôže"),
        ("PC\u{200b}", "ktorý tam byť nemôže"),
        ("PC.", "„.“"),
        (".PC", "„.“"),
        ("ABCDEFGHIJKLMNOP", "najviac 15 znakov, tento má 16"),
        ("-PC", "Pomlčka"),
        ("PC-", "Pomlčka"),
        ("-", "Pomlčka"),
        ("Localhost", "vyhradil"),
        ("SYSTEM", "vyhradil"),
    ] {
        for named in both {
            let problem = named.check(bad).unwrap_err();
            assert!(problem.contains(part), "{bad:?}: {problem}");
        }
    }
    for c in "\"/\\[]:|<>+=;,?*&%$#@!'`~(){}^".chars() {
        let text = format!("A{c}B");
        assert!(both.iter().all(|n| n.check(&text).is_err()), "{text}");
    }
    // čím sa pravidlá líšia
    assert!(Named::Workgroup.check("2026").is_ok() && Named::Computer.check("2026").is_err());
    assert!(Named::Workgroup.check("A_B").is_ok() && Named::Computer.check("A_B").is_err());
}

#[test]
fn name_windows_already_has_may_be_wider() {
    let may = |named: Named, name: &str| named.may_exist(&Name(name.to_owned()));
    for good in ["MOJA SKUPINA", "Dielňa", "A.B", "-", "LOCAL"] {
        assert!(
            may(Named::Workgroup, good) && may(Named::Computer, good),
            "{good}"
        );
    }
    for bad in ["", " A", "A ", "A\0", "A\nB", r"A\B", "A/B", "A:B", "A*"] {
        assert!(
            !may(Named::Workgroup, bad) && !may(Named::Computer, bad),
            "{bad:?}"
        );
    }
    assert!(may(Named::Computer, &"a".repeat(63)) && !may(Named::Computer, &"a".repeat(64)));
    assert!(may(Named::Workgroup, &"a".repeat(15)) && !may(Named::Workgroup, &"a".repeat(16)));
}

#[test]
fn group_and_computer_never_share_a_name() {
    let mut system = computer("STARY", "WORKGROUP");
    assert!(pick(&system, &[(GROUP, "SKUPINA"), (NAME, "PC-01")]).is_ok());
    for wrong in [
        &[(GROUP, "stary")][..],
        &[(NAME, "workgroup")],
        &[(GROUP, "pc-01"), (NAME, "PC-01")],
        // ani s názvom, ktorý sa práve opúšťa
        &[(GROUP, "STARY"), (NAME, "PC-01")],
    ] {
        assert!(pick(&system, wrong).unwrap_err().contains("rovnako"));
    }
    // pred reštartom platia oba názvy počítača
    system.set(&Place::ComputerName, named("PC-01"));
    assert!(pick(&system, &[(GROUP, "STARY")]).is_err());
    assert!(pick(&system, &[(GROUP, "PC-01")]).is_err());
    // to, čo už platí, sa s ničím nebije
    assert!(pick(&system, &[(GROUP, "WORKGROUP"), (NAME, "PC-01")]).is_ok());
}

#[test]
fn empty_field_changes_nothing() {
    let catalog = embedded().unwrap().settings;
    let mut system = computer("STARY", "MOJA SKUPINA");
    system.set(&Place::VolumeLabel, labelled("Windows"));
    for id in [GROUP, NAME, LABEL] {
        let setting = find(&catalog, id);
        assert!(!setting.recommended);
        assert_eq!(outcome(&mut system, setting).0, Outcome::AlreadySet);
        assert!(choose(&system, &catalog, &[setting.choice()]).is_err());
    }
    assert_eq!(system.writes(), 0);
    let shown = current(&system, find(&catalog, GROUP));
    assert_eq!(shown, [(Place::Workgroup, named("MOJA SKUPINA"))]);
}

#[test]
fn settings_that_exclude_each_other_are_never_chosen_together() {
    let system = Memory::new(Vec::new());
    let catalog = embedded().unwrap().settings;
    let [screen, sleep] = ["pocitac.obrazovka-spanok", "pocitac.spanok-v-sieti"];
    let choose = |ids: &[&str]| {
        let choices = ids.iter().map(|id| find(&catalog, id).choice());
        choose(&system, &catalog, &choices.collect::<Vec<_>>())
    };
    assert!(choose(&[screen]).is_ok() && choose(&[sleep]).is_ok());
    for both in [[screen, sleep], [sleep, screen]] {
        assert!(choose(&both).unwrap_err().contains("vyber iba jednu"));
    }
}

#[test]
fn letter_case_is_not_a_change() {
    let mut system = computer("Pc-01", "Skupina");
    let chosen = pick(&system, &[(GROUP, "SKUPINA"), (NAME, "PC-01")]).unwrap();
    for setting in &chosen {
        assert_eq!(outcome(&mut system, setting).0, Outcome::AlreadySet);
    }
    assert_eq!(system.writes(), 0);
}

#[test]
fn new_name_waits_for_a_restart_and_can_still_be_undone() {
    let catalog = embedded().unwrap().settings;
    let mut system = computer("Stary-PC", "MOJA SKUPINA");
    let chosen = pick(&system, &[(GROUP, "SKUPINA"), (NAME, "PC-01")]).unwrap();
    let all: Vec<&Setting> = chosen.iter().collect();
    assert_eq!(before_restart(&system, all[1]), None);
    let (results, record) = run(&mut system, &all);
    assert!(results.iter().all(|r| r.outcome == Outcome::Changed));

    // nastavené, ale platí ešte starý; druhýkrát sa nezapisuje
    assert_eq!(
        before_restart(&system, all[1]),
        Some(Name("STARY-PC".to_owned()))
    );
    assert_eq!(before_restart(&system, all[0]), None);
    let writes = system.writes();
    let (results, again) = run(&mut system, &all);
    assert!(results.iter().all(|r| r.outcome == Outcome::AlreadySet));
    assert!(again.entries.is_empty() && system.writes() == writes);

    let record = Record::from_json(&record.to_json().unwrap()).unwrap();
    let undone = undo(&mut system, &catalog, &record);
    assert!(undone.iter().all(|r| *r == RevertOutcome::Restored));
    // presne pôvodné, aj s veľkosťou písmen a medzerou
    let text = |place| format!("{:?}", system.get(place).unwrap());
    assert!(text(&Place::ComputerName).contains("\"Stary-PC\""));
    assert!(text(&Place::Workgroup).contains("\"MOJA SKUPINA\""));
}

#[test]
fn forged_name_in_a_record_is_rejected() {
    let catalog = embedded().unwrap().settings;
    let mut system = computer("PC-01", "SKUPINA");
    let long = "A".repeat(16);
    for (original, applied) in [
        (r"A\\B", "SKUPINA"),
        ("", "SKUPINA"),
        (" A", "SKUPINA"),
        (r"A\u0000", "SKUPINA"),
        (long.as_str(), "SKUPINA"),
        // taký text by ZORA nikdy nenastavila
        ("WORKGROUP", "MOJA SKUPINA"),
        ("WORKGROUP", ""),
        ("WORKGROUP", long.as_str()),
    ] {
        let text = format!(
            r#"{{"format":1,"entries":[{{"setting":"{GROUP}","changes":[{{"place":"workgroup",
            "original":{{"name":"{original}"}},"applied":{{"name":"{applied}"}}}}]}}]}}"#
        );
        let record = Record::from_json(&text).unwrap();
        let results = undo(&mut system, &catalog, &record);
        assert!(
            matches!(results[..], [RevertOutcome::Rejected(_)]),
            "{original:?}"
        );
    }
    // text patrí iba na svoje miesto
    for (setting, place) in [
        (NAME, r#""workgroup""#),
        (GROUP, r#""computer-name""#),
        ("pocitac.casove-pasmo", r#""time-zone""#),
    ] {
        let text = format!(
            r#"{{"format":1,"entries":[{{"setting":"{setting}","changes":[{{"place":{place},
            "original":{{"name":"A"}},"applied":{{"name":"B"}}}}]}}]}}"#
        );
        let record = Record::from_json(&text).unwrap();
        let results = undo(&mut system, &catalog, &record);
        assert!(
            matches!(results[..], [RevertOutcome::Rejected(_)]),
            "{setting}"
        );
    }
    assert_eq!(system.writes(), 0);
}

#[test]
fn managed_computer_keeps_its_names() {
    // v doméne sa miesta tvária ako neprítomné
    let mut system = Memory::new(vec![]);
    system.active = Some(Name("STARY".to_owned()));
    let chosen = pick(&system, &[(GROUP, "SKUPINA"), (NAME, "PC-01")]).unwrap();
    for setting in &chosen {
        let status = plan(&system, [setting]).remove(0).status;
        assert!(matches!(
            status,
            Status::NotApplicable(NotApplicable::Absent(_))
        ));
        assert!(matches!(
            outcome(&mut system, setting).0,
            Outcome::NotApplicable(_)
        ));
        assert_eq!(before_restart(&system, setting), None);
    }
    assert_eq!(system.writes(), 0);

    // počítač sa do domény dostal až po zmene: vrátenie nič nezapíše
    let mut free = computer("STARY", "WORKGROUP");
    let (_, record) = run(&mut free, &chosen.iter().collect::<Vec<_>>());
    let catalog = embedded().unwrap().settings;
    let results = undo(&mut system, &catalog, &record);
    assert!(
        results
            .iter()
            .all(|r| matches!(r, RevertOutcome::Absent(_)))
    );
    assert_eq!(system.writes(), 0);
}

#[test]
fn name_that_could_not_be_returned_is_left_alone() {
    let mut system = computer("STARY", "A/B");
    let chosen = pick(&system, &[(GROUP, "SKUPINA")]).unwrap();
    assert!(matches!(
        outcome(&mut system, &chosen[0]).0,
        Outcome::Unknown(_)
    ));
    assert_eq!(system.writes(), 0);

    let mut system =
        computer("STARY", "WORKGROUP").with_fault(&Place::Workgroup, Fault::IgnoreWrites);
    let (result, record) = outcome(&mut system, &chosen[0]);
    assert!(matches!(result, Outcome::Failed { restored: true, .. }));
    assert!(record.entries.is_empty());
}

#[test]
fn unknown_edition_is_told_even_without_a_text() {
    let catalog = embedded().unwrap().settings;
    let mut system = computer("STARY", "WORKGROUP");
    for edition in [None, Some(Edition::Home)] {
        system.windows = Ok(Windows {
            edition,
            build: 26100,
        });
        let status = plan(&system, [find(&catalog, GROUP)]).remove(0).status;
        let applies = !matches!(status, Status::NotApplicable(_));
        assert_eq!(applies, edition.is_some());
    }
}

#[test]
fn volume_label_has_its_own_rules() {
    let check = |text: &str| Named::Volume.check(text);
    for good in ["WIN11", "Môj disk 1", "win-11_(C)", &"ž".repeat(32), "2026"] {
        assert_eq!(check(good), Ok(()), "{good}");
    }
    for (bad, part) in [
        ("", "prázdny"),
        (" C", "na začiatku ani na konci"),
        ("C\u{a0}", "na začiatku ani na konci"),
        ("a\tb", "ktorý tam byť nemôže"),
        ("a\0", "ktorý tam byť nemôže"),
        // znaky, ktoré nevidno alebo otáčajú smer písma
        ("a\u{200b}b", "ktorý tam byť nemôže"),
        ("a\u{202e}b", "ktorý tam byť nemôže"),
        ("a:b", "„:“"),
        (r"C:\", "„:“"),
        (&"a".repeat(33), "najviac 32 znakov, tento má 33"),
        // dva znaky UTF-16 na jeden obrázok
        (&"😀".repeat(17), "tento má 34"),
    ] {
        let problem = check(bad).unwrap_err();
        assert!(problem.contains(part), "{bad:?}: {problem}");
    }
}

#[test]
fn volume_label_changes_exactly_and_returns_any_original() {
    let catalog = embedded().unwrap().settings;
    // Veľkosť písmen je pri disku zmena; pôvodný názov môže byť prázdny aj taký, aký ZORA nepustí.
    for original in ["win11", "", " a*b?", "a\nb", &"x".repeat(32)] {
        let mut system = Memory::new(vec![(Place::VolumeLabel, labelled(original))]);
        let chosen = pick(&system, &[(LABEL, "WIN11")]).unwrap();
        let (result, record) = outcome(&mut system, &chosen[0]);
        assert_eq!(result, Outcome::Changed, "{original:?}");
        assert_eq!(system.get(&Place::VolumeLabel), Some(&labelled("WIN11")));
        let record = Record::from_json(&record.to_json().unwrap()).unwrap();
        let undone = undo(&mut system, &catalog, &record);
        assert_eq!(undone, [RevertOutcome::Restored]);
        assert_eq!(system.get(&Place::VolumeLabel), Some(&labelled(original)));
    }
    // Rovnaký názov ako počítač alebo skupina disku neprekáža.
    let system = computer("PC-01", "SKUPINA");
    assert!(pick(&system, &[(LABEL, "PC-01"), (GROUP, "DOMA")]).is_ok());

    // Podvrhnutý záznam: iný druh stavu, pridlhý pôvodný a názov, ktorý by ZORA nenastavila.
    let mut system = Memory::new(vec![(Place::VolumeLabel, labelled("WIN11"))]);
    let long = "a".repeat(33);
    for (kind, original, applied) in [
        ("name", "A", "WIN11"),
        ("label", long.as_str(), "WIN11"),
        ("label", r"A\u0000", "WIN11"),
        ("label", "A", r"C:\\x"),
        ("label", "A", ""),
    ] {
        let text = format!(
            r#"{{"format":1,"entries":[{{"setting":"{LABEL}","changes":[{{"place":"volume-label",
            "original":{{"{kind}":"{original}"}},"applied":{{"{kind}":"{applied}"}}}}]}}]}}"#
        );
        let record = Record::from_json(&text).unwrap();
        let results = undo(&mut system, &catalog, &record);
        assert!(
            matches!(results[..], [RevertOutcome::Rejected(_)]),
            "{original:?} {applied:?}"
        );
    }
    assert_eq!(system.writes(), 0);
}
