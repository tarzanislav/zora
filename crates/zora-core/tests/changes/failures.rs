//! Čo sa stane, keď niečo nevyjde alebo sa voľba počítača netýka.

use zora_core::apply::{Outcome, apply};
use zora_core::catalog::{Edition, ExplorerOption, RegistryData, Scope, ServiceStart, Setting};
use zora_core::plan::{NotApplicable, Status, plan};
use zora_core::record::Record;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::state::{Place, State};
use zora_core::system::SystemError;

use crate::memory::{Fault, Memory};
use crate::{
    BALANCED, SAVER, find, invented, invented_service, outcome, places, power, real_catalog, run,
    service, undo,
};

const EXTENSIONS: &str = "konto.pripony-suborov";
const ANIMATIONS: &str = "konto.bez-animacii";
const EDGE: &str = "pocitac.edge-na-pozadi";
const SLEEP: &str = "pocitac.obrazovka-spanok";

/// Počítač, na ktorom sú všetky animácie zapnuté.
fn animated(setting: &Setting) -> Memory {
    let on = |place| (place, State::Switch(true));
    Memory::new(places(setting).into_iter().map(on).collect())
}

fn all_animated(system: &Memory, setting: &Setting) -> bool {
    let on = State::Switch(true);
    places(setting).iter().all(|p| system.get(p) == Some(&on))
}

fn only_status(system: &Memory, setting: &Setting) -> Status {
    plan(system, [setting]).remove(0).status
}

#[test]
fn denied_write_fails_alone_and_the_rest_continues() {
    let catalog = real_catalog();
    let (extensions, edge) = (find(&catalog, EXTENSIONS), find(&catalog, EDGE));
    let place = &places(extensions)[0];
    let mut system = Memory::new(vec![(place.clone(), State::Switch(false))])
        .with_fault(place, Fault::DenyWritesAfter(0));
    let (results, record) = run(&mut system, &[extensions, edge]);
    assert_eq!(
        results[0].outcome,
        Outcome::Failed {
            reason: SystemError::Denied.to_string(),
            restored: true
        }
    );
    assert_eq!(results[1].outcome, Outcome::Changed);
    // V zázname je iba to, čo sa naozaj zmenilo.
    assert_eq!(record.entries.len(), 1);
    assert_eq!(record.entries[0].setting, EDGE);
    assert_eq!(system.get(place), Some(&State::Switch(false)));
}

#[test]
fn silently_ignored_write_is_not_reported_as_success() {
    let catalog = real_catalog();
    let edge = find(&catalog, EDGE);
    let mut system = Memory::new(vec![]).with_fault(&places(edge)[0], Fault::IgnoreWrites);
    let (result, record) = outcome(&mut system, edge);
    assert!(
        matches!(&result, Outcome::Failed { reason, restored: true }
            if reason.contains("zmenu nevykonal")),
        "{result:?}"
    );
    assert!(record.entries.is_empty());
}

#[test]
fn failure_in_the_middle_puts_back_what_was_written() {
    let catalog = real_catalog();
    let setting = find(&catalog, ANIMATIONS);
    let count = setting.operations.len();
    for failing in 0..count {
        for fault in [Fault::DenyWritesAfter(0), Fault::IgnoreWrites] {
            let mut system = animated(setting).with_fault(&places(setting)[failing], fault);
            let (result, record) = outcome(&mut system, setting);
            assert!(matches!(result, Outcome::Failed { restored: true, .. }));
            assert!(record.entries.is_empty());
            assert!(all_animated(&system, setting));
        }
    }
}

#[test]
fn half_done_write_of_one_place_is_put_back() {
    let setting = invented_service(true);
    let place = &places(&setting)[0];
    let original = service(ServiceStart::Automatic, true);
    let mut system = Memory::new(vec![(place.clone(), original.clone())])
        .with_fault(place, Fault::BreakFirstWrite);
    let (result, _) = outcome(&mut system, &setting);
    assert!(matches!(result, Outcome::Failed { restored: true, .. }));
    assert_eq!(system.get(place), Some(&original));

    let catalog = real_catalog();
    let sleep = find(&catalog, SLEEP);
    let original = power(&[(BALANCED, 60, Some(60)), (SAVER, 60, Some(60))]);
    let computer = places(sleep).into_iter().map(|p| (p, original.clone()));
    let mut system =
        Memory::new(computer.collect()).with_fault(&places(sleep)[1], Fault::BreakFirstWrite);
    let (result, _) = outcome(&mut system, sleep);
    assert!(matches!(result, Outcome::Failed { restored: true, .. }));
    assert!(
        places(sleep)
            .iter()
            .all(|p| system.get(p) == Some(&original))
    );
}

#[test]
fn failed_rollback_is_admitted_and_stays_in_the_record() {
    let catalog = real_catalog();
    let setting = find(&catalog, ANIMATIONS);
    let all = places(setting);
    // Prvé miesto sa zapísať dá, vrátiť už nie; druhé sa nedá zapísať vôbec.
    let mut system = animated(setting)
        .with_fault(&all[0], Fault::DenyWritesAfter(1))
        .with_fault(&all[1], Fault::DenyWritesAfter(0));
    let (result, record) = outcome(&mut system, setting);
    assert!(matches!(
        result,
        Outcome::Failed {
            restored: false,
            ..
        }
    ));
    assert_eq!(record.entries.len(), 1);

    // Keď prekážka pominie, záznam stačí na úplné vrátenie.
    system.repair();
    undo(&mut system, &catalog, &record);
    assert!(all_animated(&system, setting));
}

#[test]
fn original_state_is_saved_before_the_first_write() {
    let catalog = real_catalog();
    let edge = find(&catalog, EDGE);
    let mut system = Memory::new(vec![]);
    let mut saved = Vec::new();
    let mut record = Record::default();
    let mut save = |record: &Record| {
        saved.push(record.clone());
        Ok(())
    };
    let computer = Scope::Computer;
    apply(
        &mut system,
        computer,
        &[edge],
        &mut record,
        &mut save,
        &mut |_| {},
    );
    assert_eq!(saved, [record]);

    // Bez uloženého záznamu sa nezapíše nič.
    let mut system = Memory::new(vec![]);
    let mut record = Record::default();
    let mut save = |_: &Record| Err("disk je plný".to_owned());
    let results = apply(
        &mut system,
        computer,
        &[edge],
        &mut record,
        &mut save,
        &mut |_| {},
    );
    assert!(
        matches!(&results[0].outcome, Outcome::Failed { reason, restored: true }
            if reason.contains("disk je plný"))
    );
    assert_eq!(system.writes(), 0);
    assert!(record.entries.is_empty());
}

#[test]
fn crash_in_the_middle_can_be_undone_from_the_saved_record() {
    let catalog = real_catalog();
    let sleep = find(&catalog, SLEEP);
    let all = places(sleep);
    let original = power(&[(BALANCED, 60, Some(60)), (SAVER, 60, Some(60))]);
    let computer = || all.iter().map(|p| (p.clone(), original.clone())).collect();
    let (_, record) = outcome(&mut Memory::new(computer()), sleep);

    // Prvé miesto je zapísané celé, druhé iba v jednom pláne, tretie vôbec.
    let mut system = Memory::new(computer());
    system.set(
        &all[0],
        power(&[(BALANCED, 900, Some(900)), (SAVER, 900, Some(900))]),
    );
    system.set(
        &all[1],
        power(&[(BALANCED, 0, Some(1800)), (SAVER, 60, Some(60))]),
    );
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [
            RevertOutcome::AlreadyOriginal,
            RevertOutcome::Restored,
            RevertOutcome::Restored
        ]
    );
    assert!(all.iter().all(|p| system.get(p) == Some(&original)));
}

#[test]
fn change_made_by_someone_else_is_not_overwritten() {
    let catalog = real_catalog();
    let edge = find(&catalog, EDGE);
    let all = places(edge);
    let mut system = Memory::new(vec![]);
    let (_, record) = outcome(&mut system, edge);
    let foreign = State::Registry(Some(RegistryData::Dword(1)));
    system.set(&all[0], foreign.clone());
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [
            RevertOutcome::Restored,
            RevertOutcome::ChangedByOther {
                now: foreign.clone()
            }
        ]
    );
    assert_eq!(system.get(&all[0]), Some(&foreign));
    assert_eq!(system.get(&all[1]), None);
}

#[test]
fn foreign_change_of_one_power_plan_is_kept_and_a_removed_plan_does_not_matter() {
    let catalog = real_catalog();
    let sleep = find(&catalog, SLEEP);
    let all = places(sleep);
    let original = power(&[(BALANCED, 60, Some(60)), (SAVER, 60, Some(60))]);
    let computer = all.iter().map(|p| (p.clone(), original.clone()));
    let mut system = Memory::new(computer.collect());
    let (_, record) = outcome(&mut system, sleep);

    let foreign = power(&[(BALANCED, 900, Some(900)), (SAVER, 5, Some(900))]);
    system.set(&all[0], foreign.clone());
    let set = system.get(&all[1]).cloned();
    assert_eq!(
        set,
        Some(power(&[(BALANCED, 0, Some(1800)), (SAVER, 0, Some(1800))]))
    );
    system.set(&all[1], power(&[(BALANCED, 0, Some(1800))]));

    let undone = undo(&mut system, &catalog, &record);
    assert!(matches!(undone[2], RevertOutcome::ChangedByOther { .. }));
    assert_eq!(undone[1], RevertOutcome::Restored);
    assert_eq!(system.get(&all[0]), Some(&foreign));
    assert_eq!(
        system.get(&all[1]),
        Some(&power(&[(BALANCED, 60, Some(60))]))
    );
}

#[test]
fn foreign_change_of_any_single_part_is_noticed() {
    let catalog = real_catalog();
    let sleep = find(&catalog, SLEEP);
    let place = &places(sleep)[0];
    let mut system = Memory::new(vec![(place.clone(), power(&[(SAVER, 60, Some(60))]))]);
    let (_, record) = outcome(&mut system, sleep);
    for foreign in [(SAVER, 900, Some(5)), (SAVER, 5, Some(900))] {
        system.set(place, power(&[foreign]));
        let undone = undo(&mut system, &catalog, &record);
        assert!(matches!(undone[..], [RevertOutcome::ChangedByOther { .. }]));
    }

    let setting = invented_service(true);
    let place = &places(&setting)[0];
    let mut system = Memory::new(vec![(
        place.clone(),
        service(ServiceStart::Automatic, true),
    )]);
    let (_, record) = outcome(&mut system, &setting);
    system.set(place, service(ServiceStart::Manual, false));
    let undone = undo(&mut system, &[setting], &record);
    assert!(matches!(undone[..], [RevertOutcome::ChangedByOther { .. }]));
}

#[test]
fn everything_is_undone_in_the_opposite_order() {
    let catalog = real_catalog();
    let (edge, extensions) = (find(&catalog, EDGE), find(&catalog, EXTENSIONS));
    let mut system = Memory::new(vec![(places(extensions)[0].clone(), State::Switch(false))]);
    let (_, record) = run(&mut system, &[edge, extensions]);
    let mut done = std::mem::take(&mut system.log);
    assert_eq!(done.len(), 3);
    undo(&mut system, &catalog, &record);
    done.reverse();
    assert_eq!(system.log, done);

    // Rovnako aj vtedy, keď voľba zlyhá v polovici.
    let animations = find(&catalog, ANIMATIONS);
    let all = places(animations);
    let mut system = animated(animations).with_fault(&all[2], Fault::DenyWritesAfter(0));
    outcome(&mut system, animations);
    let expected = [&all[0], &all[1], &all[2], &all[1], &all[0]];
    assert!(system.log.iter().eq(expected));
}

#[test]
fn failed_revert_can_be_repeated() {
    let setting = invented_service(true);
    let place = &places(&setting)[0];
    let original = service(ServiceStart::Automatic, true);
    let mut system = Memory::new(vec![(place.clone(), original.clone())]);
    let (_, record) = outcome(&mut system, &setting);
    let catalog = [setting];
    system = system.with_fault(place, Fault::BreakFirstWrite);
    let first = undo(&mut system, &catalog, &record);
    assert!(matches!(first[..], [RevertOutcome::Failed(_)]));
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored]
    );
    assert_eq!(system.get(place), Some(&original));
}

#[test]
fn service_is_stopped_only_when_the_catalog_says_so() {
    for stop in [true, false] {
        let setting = invented_service(stop);
        let place = &places(&setting)[0];
        let original = service(ServiceStart::Automatic, true);
        let mut system = Memory::new(vec![(place.clone(), original.clone())]);
        let (result, record) = outcome(&mut system, &setting);
        assert_eq!(result, Outcome::Changed);
        assert_eq!(
            system.get(place),
            Some(&service(ServiceStart::Disabled, !stop))
        );
        if !stop {
            // Zakázaná služba po reštarte nebeží; to nie je cudzia zmena.
            system.set(place, service(ServiceStart::Disabled, false));
        }
        assert_eq!(
            undo(&mut system, &[setting], &record),
            [RevertOutcome::Restored]
        );
        assert_eq!(
            system.get(place),
            Some(&service(ServiceStart::Automatic, stop))
        );
    }
}

#[test]
fn missing_service_is_not_an_error() {
    let system = Memory::new(vec![]);
    let status = only_status(&system, &invented_service(true));
    assert!(matches!(
        status,
        Status::NotApplicable(NotApplicable::Absent(_))
    ));
}

#[test]
fn missing_part_is_left_out_and_the_rest_is_set() {
    let catalog = real_catalog();
    let sleep = find(&catalog, SLEEP);
    let all = places(sleep);
    let original = power(&[(BALANCED, 60, None)]);
    let mut system = Memory::new(vec![(all[0].clone(), original)]);
    let (results, record) = run(&mut system, &[sleep]);
    assert_eq!(results[0].outcome, Outcome::Changed);
    assert_eq!(results[0].left_out.len(), 2);
    assert_eq!(record.entries[0].changes.len(), 1);
    assert_eq!(system.get(&all[0]), Some(&power(&[(BALANCED, 900, None)])));
}

#[test]
fn battery_only_setting_does_not_concern_a_computer_without_a_battery() {
    let setting = invented(
        r#"{ "power": { "subgroup": "00000000-0000-0000-0000-000000000001",
            "setting": "00000000-0000-0000-0000-000000000002", "ac": null, "dc": 5 } }"#,
    );
    let system = Memory::new(vec![(
        places(&setting)[0].clone(),
        power(&[(SAVER, 1, None)]),
    )]);
    let status = only_status(&system, &setting);
    assert!(
        matches!(&status, Status::NotApplicable(NotApplicable::Absent(reason))
            if reason.contains("batériu")),
        "{status:?}"
    );
}

#[test]
fn wrong_edition_and_old_build_do_not_apply() {
    let setting = invented_service(true);
    let mut system = Memory::new(vec![]);
    let mut windows = system.windows.clone().unwrap();
    for edition in [Some(Edition::Home), None] {
        windows.edition = edition;
        system.windows = Ok(windows);
        assert_eq!(
            only_status(&system, &setting),
            Status::NotApplicable(NotApplicable::Edition(edition))
        );
    }
    windows.edition = Some(Edition::Education);
    windows.build = 21999;
    system.windows = Ok(windows);
    let (result, _) = outcome(&mut system, &setting);
    let reason = NotApplicable::Build {
        current: 21999,
        required: 22000,
    };
    assert_eq!(result, Outcome::NotApplicable(reason));
    assert_eq!((system.reads(), system.writes()), (0, 0));
}

#[test]
fn unknown_state_is_never_changed() {
    let catalog = real_catalog();
    let edge = find(&catalog, EDGE);
    let all = places(edge);

    let mut system = Memory::new(vec![]).with_fault(&all[1], Fault::DenyRead);
    assert!(matches!(outcome(&mut system, edge).0, Outcome::Unknown(_)));
    assert_eq!(system.writes(), 0);

    // Iný typ hodnoty: pôvodný stav by záznam pri vrátení neprijal, preto sa ani nezmení.
    let text = State::Registry(Some(RegistryData::String("1".to_owned())));
    let mut system = Memory::new(vec![(all[0].clone(), text)]);
    assert!(matches!(outcome(&mut system, edge).0, Outcome::Unknown(_)));
    assert_eq!(system.writes(), 0);

    let mut system = Memory::new(vec![]);
    system.windows = Err(SystemError::Other("skúška".to_owned()));
    assert!(matches!(only_status(&system, edge), Status::Unknown(r) if r.contains("skúška")));

    // Úkon bez vlastného kódu sa nesmie tváriť ako hotový.
    let special = invented(r#"{ "special": "system-protection" }"#);
    assert!(matches!(
        only_status(&Memory::new(vec![]), &special),
        Status::Unknown(_)
    ));
}

#[test]
fn progress_announces_start_and_end_of_every_step() {
    let catalog = real_catalog();
    let selected: Vec<&Setting> = catalog.iter().collect();
    let mut system = Memory::new(vec![]);
    let mut record = Record::default();
    let mut seen = Vec::new();
    apply(
        &mut system,
        Scope::Computer,
        &selected,
        &mut record,
        &mut |_| Ok(()),
        &mut |p| {
            assert_eq!(p.total, catalog.len());
            seen.push((p.index, p.setting.to_owned(), p.result.is_some()));
        },
    );
    let expected: Vec<_> = catalog
        .iter()
        .enumerate()
        .flat_map(|(i, s)| [(i, s.id.clone(), false), (i, s.id.clone(), true)])
        .collect();
    assert_eq!(seen, expected);

    // Pri vrátení sa ide odzadu, aj vnútri jednej voľby.
    let mut system = Memory::new(vec![]);
    let (_, record) = outcome(&mut system, find(&catalog, EDGE));
    let mut order = Vec::new();
    revert(&mut system, Scope::Computer, &catalog, &record, &mut |p| {
        assert_eq!((p.index, p.total), (order.len() / 2, 2));
        order.push(p.result.map(|r| format!("{:?}", r.place)));
    });
    let names = ["StartupBoostEnabled", "BackgroundModeEnabled"];
    assert_eq!(order.len(), 4);
    for (step, name) in order.chunks(2).zip(names) {
        assert!(step[0].is_none());
        assert!(step[1].as_ref().is_some_and(|place| place.contains(name)));
    }
}

#[test]
fn one_part_never_touches_settings_of_the_other() {
    let catalog = real_catalog();
    let settings = [find(&catalog, EDGE), find(&catalog, EXTENSIONS)];
    let place = Place::Explorer(ExplorerOption::ShowFileExtensions);
    for (scope, own) in [(Scope::Computer, 0), (Scope::Account, 1)] {
        let hidden = || Memory::new(vec![(place.clone(), State::Switch(false))]);
        let mut system = hidden();
        let mut record = Record::default();
        let results = apply(
            &mut system,
            scope,
            &settings,
            &mut record,
            &mut |_| Ok(()),
            &mut |_| {},
        );
        assert_eq!(results[own].outcome, Outcome::Changed);
        assert!(
            matches!(&results[1 - own].outcome, Outcome::Failed { reason, restored: true }
                if reason.contains("druhej časti"))
        );
        assert_eq!(record.entries.len(), 1);
        assert_eq!(record.entries[0].setting, settings[own].id);

        // Ani podvrhnutý záznam nepresvedčí jednu časť, aby vrátila zmenu druhej.
        let (_, both) = run(&mut hidden(), &settings);
        let mut system = hidden();
        run(&mut system, &settings);
        for result in revert(&mut system, scope, &catalog, &both, &mut |_| {}) {
            let is_own = result.setting == settings[own].id;
            assert_eq!(
                matches!(result.outcome, RevertOutcome::Restored),
                is_own,
                "{result:?}"
            );
            assert_eq!(
                matches!(result.outcome, RevertOutcome::Rejected(_)),
                !is_own
            );
        }
    }
}

/// Služba, ktorá sa už nespustí, nesmie ostať zakázaná.
#[test]
fn start_mode_returns_even_when_the_service_does_not_start() {
    let setting = invented_service(true);
    let place = &places(&setting)[0];
    let original = service(ServiceStart::Manual, true);
    let mut system = Memory::new(vec![(place.clone(), original.clone())]);
    let (_, record) = outcome(&mut system, &setting);
    let disabled = system.get(place).cloned();

    // Keď sa nedá vrátiť ani spôsob spúšťania, nie je hotové nič.
    let mut system = system.with_fault(place, Fault::DenyWritesAfter(0));
    let undone = undo(&mut system, std::slice::from_ref(&setting), &record);
    assert!(matches!(undone[..], [RevertOutcome::Failed(_)]));
    assert_eq!(system.get(place), disabled.as_ref());

    system.repair();
    let mut system = system.with_fault(place, Fault::NeverStarts);
    for _ in 0..2 {
        let undone = undo(&mut system, std::slice::from_ref(&setting), &record);
        assert!(
            matches!(&undone[..], [RevertOutcome::NotStarted(reason)] if reason.contains("prerušilo")),
            "{undone:?}"
        );
        let stopped = service(ServiceStart::Manual, false);
        assert_eq!(system.get(place), Some(&stopped));
    }
    system.repair();
    let undone = undo(&mut system, &[setting], &record);
    assert_eq!(undone, [RevertOutcome::Restored]);
    assert_eq!(system.get(place), Some(&original));
}

/// Čo z počítača medzitým zmizlo, vracať netreba, a to platí nabudúce rovnako.
#[test]
fn vanished_place_needs_no_return() {
    let setting = invented_service(true);
    let place = &places(&setting)[0];
    let mut system = Memory::new(vec![(place.clone(), service(ServiceStart::Manual, true))]);
    let (_, record) = outcome(&mut system, &setting);
    system.remove(place);
    let writes = system.writes();
    let undone = undo(&mut system, &[setting], &record);
    assert!(
        matches!(&undone[..], [RevertOutcome::Absent(reason)] if reason.contains("nie je")),
        "{undone:?}"
    );
    assert_eq!(system.writes(), writes);
}
