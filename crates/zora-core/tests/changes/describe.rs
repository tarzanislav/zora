//! Zobrazenie „z čoho na čo“.

use zora_core::catalog::{ExplorerOption, Hive, RegistryData, ServiceStart, VisualEffect};
use zora_core::describe::describe;
use zora_core::state::{Place, State, TimeZoneState};

use crate::{BALANCED, SAVER, power, service};

const SCREEN: &str = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
const LID: &str = "5ca83367-6e45-459f-a27b-476b1d01c936";

fn power_place(setting: &str) -> Place {
    Place::Power {
        subgroup: "00000000-0000-0000-0000-000000000001".to_owned(),
        setting: setting.to_owned(),
    }
}

fn value() -> Place {
    Place::Registry {
        hive: Hive::LocalMachine,
        key: r"SOFTWARE\Policies\Microsoft\Priklad".to_owned(),
        value: "Vzor".to_owned(),
    }
}

fn text(text: &str) -> State {
    State::Registry(Some(RegistryData::String(text.to_owned())))
}

#[test]
fn power_is_shown_in_minutes_for_all_plans_together() {
    let from = power(&[(BALANCED, 300, Some(90)), (SAVER, 0, Some(7200))]);
    let to = power(&[(BALANCED, 900, Some(900)), (SAVER, 900, Some(900))]);
    assert_eq!(
        describe(&power_place(SCREEN), &from, &to),
        [
            "vypnutie obrazovky v sieti: nikdy / po 5 min → po 15 min",
            "vypnutie obrazovky na batérii: po 90 s / po 2 h → po 15 min",
        ]
    );
}

#[test]
fn only_changed_parts_are_shown() {
    let from = power(&[(BALANCED, 1, None), (SAVER, 0, None)]);
    let to = power(&[(BALANCED, 0, None), (SAVER, 0, None)]);
    assert_eq!(
        describe(&power_place(LID), &from, &to),
        ["zatvorenie veka v sieti: uspať → nič"]
    );
    assert!(describe(&power_place(LID), &to, &to).is_empty());
    assert_eq!(
        describe(
            &Place::Service("Vymyslena".to_owned()),
            &service(ServiceStart::Automatic, true),
            &service(ServiceStart::Disabled, false),
        ),
        [
            "služba Vymyslena, spúšťanie: automaticky → zakázané",
            "služba Vymyslena, beh: beží → zastavená",
        ]
    );
}

#[test]
fn unknown_power_setting_is_shown_as_a_number() {
    let place = power_place("00000000-0000-0000-0000-00000000000a");
    let lines = describe(
        &place,
        &power(&[(SAVER, 60, None)]),
        &power(&[(SAVER, 5, None)]),
    );
    assert_eq!(
        lines,
        ["napájanie 00000000-0000-0000-0000-00000000000a v sieti: 60 → 5"]
    );
}

#[test]
fn switches_zone_and_registry_are_readable() {
    let effect = Place::SystemParameter(VisualEffect::MenuFade);
    assert_eq!(
        describe(&effect, &State::Switch(true), &State::Switch(false)),
        ["prelínanie ponúk: zapnuté → vypnuté"]
    );
    let extensions = Place::Explorer(ExplorerOption::ShowFileExtensions);
    assert_eq!(
        describe(&extensions, &State::Switch(false), &State::Switch(true)),
        ["prípony súborov: vypnuté → zapnuté"]
    );
    let zone = |id: &str, automatic_daylight_saving| {
        State::TimeZone(TimeZoneState {
            id: id.to_owned(),
            automatic_daylight_saving,
        })
    };
    assert_eq!(
        describe(&Place::TimeZone, &zone("UTC", false), &zone("Iné", true)),
        [
            "časové pásmo: UTC → Iné",
            "automatický letný čas: vypnuté → zapnuté"
        ]
    );
    let number = State::Registry(Some(RegistryData::Dword(255)));
    assert_eq!(
        describe(&value(), &State::Registry(None), &number),
        ["Vzor: nenastavené → 255"]
    );
}

#[test]
fn text_from_the_registry_cannot_break_the_output() {
    let long = format!("a\r\n{}", "b".repeat(500));
    let lines = describe(&value(), &text(&long), &text("c"));
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].contains(char::is_control));
    assert!(lines[0].chars().count() < 120, "{}", lines[0]);
}
