//! Bod obnovenia: čo sa ukáže pred behom, čo po ňom a čo sa vráti.

use zora_core::apply::Outcome;
use zora_core::describe::Words;
use zora_core::plan::{NotApplicable, Status, plan};
use zora_core::revert::RevertOutcome;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::memory::{Fault, Memory};
use crate::{find, outcome, protection, real_catalog, undo};

const POINT: &str = "pocitac.bod-obnovenia";

fn computer(on: bool, point: Option<bool>) -> Memory {
    Memory::new(vec![(Place::RestorePoint, protection(on, point))])
}

fn told(from: &State, to: &State) -> Vec<String> {
    let system = &Memory::new(Vec::new());
    let words = Words {
        catalog: &[],
        system,
    };
    words.describe(&Place::RestorePoint, from, to)
}

#[test]
fn window_tells_in_advance_that_protection_will_turn_on() {
    let catalog = real_catalog();
    // Bez práv správcu zoznam bodov nevidno.
    let status = plan(&computer(false, None), [find(&catalog, POINT)]).remove(0);
    let Status::Change(changes) = status.status else {
        panic!("{status:?}");
    };
    assert_eq!(
        told(&changes[0].original, &changes[0].applied),
        [
            "ochrana disku s Windows: vypnutá → zapnutá",
            "bod obnovenia: zistí sa s právami správcu → nový",
        ]
    );
    // O zmiznutí bodu sa pri vrátení nehovorí, lebo ostáva.
    assert_eq!(
        told(&changes[0].applied, &changes[0].original),
        ["ochrana disku s Windows: zapnutá → vypnutá"]
    );
}

#[test]
fn protection_goes_back_and_the_point_stays() {
    let catalog = real_catalog();
    let setting = find(&catalog, POINT);
    let mut system = computer(false, Some(false));
    let (result, record) = outcome(&mut system, setting);
    assert_eq!(result, Outcome::Changed);
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored]
    );
    let now = system.get(&Place::RestorePoint);
    assert_eq!(now, Some(&protection(false, Some(true))));

    // Medzitým ochranu niekto vypol sám, potom už niet čo vrátiť.
    let mut system = computer(false, Some(true));
    let left = undo(&mut system, &catalog, &record);
    assert_eq!(
        (left, system.writes()),
        (vec![RevertOutcome::AlreadyOriginal], 0)
    );
}

/// Windows vráti úspech, aj keď bod nevytvoril. Ochrana, ktorá sa pritom zapla, sa zase vypne.
#[test]
fn success_without_a_new_point_is_a_failure() {
    let catalog = real_catalog();
    let setting = find(&catalog, POINT);
    let place = &Place::RestorePoint;
    for fault in [
        Fault::IgnoreWrites,
        Fault::BreakFirstWrite,
        Fault::DenyWritesAfter(0),
    ] {
        for on in [true, false] {
            let mut system = computer(on, Some(false)).with_fault(place, fault);
            let (result, record) = outcome(&mut system, setting);
            assert!(
                matches!(result, Outcome::Failed { restored: true, .. }),
                "{fault:?} {on}: {result:?}"
            );
            assert!(record.entries.is_empty());
            assert_eq!(system.get(place), Some(&protection(on, Some(false))));
        }
    }
}

/// Počítač, ktorý vie, kedy vznikol jeho posledný bod.
struct Recent(Memory);

impl System for Recent {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.0.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.0.read(place)
    }

    fn remark(&self, place: &Place) -> Option<String> {
        (*place == Place::RestorePoint).then(|| "bod je z rána".to_owned())
    }

    fn write(&mut self, _: &Place, _: &State) -> Result<(), SystemError> {
        Err(SystemError::Denied)
    }
}

#[test]
fn point_from_today_is_enough_and_its_time_is_told() {
    let catalog = real_catalog();
    let setting = find(&catalog, POINT);
    let item = plan(&Recent(computer(true, Some(true))), [setting]).remove(0);
    assert_eq!(item.status, Status::AlreadySet);
    assert_eq!(item.left_out, ["bod je z rána"]);
    // Čas sa hovorí iba vtedy, keď ten bod stačí.
    let item = plan(&Recent(computer(true, Some(false))), [setting]).remove(0);
    assert!(matches!(item.status, Status::Change(_)) && item.left_out.is_empty());
}

#[test]
fn protection_forbidden_by_the_administrator_is_told_in_advance() {
    let catalog = real_catalog();
    let item = plan(&Memory::new(Vec::new()), [find(&catalog, POINT)]).remove(0);
    assert!(matches!(
        item.status,
        Status::NotApplicable(NotApplicable::Absent(_))
    ));
}
