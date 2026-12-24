//! Vzorky záznamov zo starších verzií. Každá ďalšia ZORA ich musí vedieť prečítať a vrátiť, inak by
//! po výmene programu nevrátila to, čo nastavila predošlá.
//!
//! V `tests/vzorky/<verzia>` sú záznamy celého katalógu tej verzie z dvoch napodobnených počítačov.
//! Hotová vzorka sa už nemení. Pred vydaním ju pre novú verziu zapíše
//! `cargo test -p zora-core --test changes -- --ignored write_samples`.

use std::fs;
use std::path::{Path, PathBuf};

use zora_core::catalog::Scope;
use zora_core::record::{ComputerRun, Record};
use zora_core::revert::{RevertOutcome, revert};
use zora_core::state::State;

use crate::every_setting::{computers, undone};
use crate::memory::Memory;
use crate::{real_catalog, run};

const PARTS: [(&str, Scope); 2] = [("konto", Scope::Account), ("pocitac", Scope::Computer)];

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vzorky")
}

#[test]
fn records_of_older_versions_are_undone_exactly() {
    let catalog = real_catalog();
    let mut count = 0;
    for version in fs::read_dir(folder()).unwrap() {
        let version = version.unwrap().path();
        if !version.is_dir() {
            continue;
        }
        for file in fs::read_dir(version).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            let (_, scope) = PARTS
                .iter()
                .find(|(part, _)| name.starts_with(part))
                .unwrap();
            let record = Record::read(fs::File::open(&path).unwrap()).unwrap();
            let changes = || record.entries.iter().flat_map(|entry| &entry.changes);
            let after = changes().map(|change| (change.place.clone(), change.applied.clone()));
            let mut system = Memory::new(after.collect());
            for undone in revert(&mut system, *scope, &catalog, &record, &mut |_| {}) {
                let at = format!("{}: {}", path.display(), undone.setting);
                assert_eq!(undone.outcome, RevertOutcome::Restored, "{at}");
            }
            for change in changes() {
                let now = system.get(&change.place).cloned();
                let now = now.unwrap_or_else(|| empty(&change.original));
                let expected = undone(&[Some(change.original.clone())]);
                assert_eq!([Some(now)], expected[..], "{}", path.display());
            }
            count += 1;
        }
    }
    assert!(count >= 4, "vzorky chýbajú");
}

/// Ako sa číta miesto, na ktorom nič nie je.
fn empty(like: &State) -> State {
    match like {
        State::Registry(_) => State::Registry(None),
        State::NetworkLogin(_) => State::NetworkLogin(None),
        State::NetworkDrive(_) => State::NetworkDrive(None),
        other => panic!("miesto zmizlo, čakám {other:?}"),
    }
}

#[test]
#[ignore = "zapisuje vzorky tejto verzie do repozitára"]
fn write_samples() {
    let folder = folder().join(env!("CARGO_PKG_VERSION"));
    fs::create_dir(&folder).expect("vzorky tejto verzie už existujú, hotové sa nemenia");
    let catalog = real_catalog();
    for (name, scope) in PARTS {
        // Prvý počítač je v bežnom stave, druhý má mnohé z toho nastavené inak.
        // Prvý záznam konta patrí k tomu istému behu ako záznam počítača, druhý je neskorší.
        for (number, start, order) in [
            (1, 1, ComputerRun::Same(1)),
            (2, 2, ComputerRun::Earlier(1)),
        ] {
            let mut all = Record::default();
            all.computer = (scope == Scope::Account).then_some(order);
            for setting in catalog.iter().filter(|setting| setting.scope == scope) {
                let mut system = Memory::new(computers(setting).swap_remove(4 * start));
                all.entries.extend(run(&mut system, &[setting]).1.entries);
            }
            let path = folder.join(format!("{name}-{number}.json"));
            fs::write(path, all.to_json().unwrap() + "\n").unwrap();
        }
    }
}
