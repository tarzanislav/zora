//! Zobrazenie „z čoho na čo“.

use zora_core::catalog::{ExplorerOption, Hive, RegistryData, ServiceStart, VisualEffect};
use zora_core::describe::{Words, technical};
use zora_core::state::{Place, State, TimeZoneState};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::memory::Memory;
use crate::{BALANCED, SAVER, invented_service, power, real_catalog, service};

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

/// Bez katalógu a bez pomoci Windows.
fn describe(place: &Place, from: &State, to: &State) -> Vec<String> {
    let system = &Memory::new(Vec::new());
    let catalog = &[];
    Words { catalog, system }.describe(place, from, to)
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

/// Všetko pozná iba Tokio a jeho názov zároveň skúša, že riadiace znaky neprejdú.
struct Tokyo;

impl System for Tokyo {
    fn windows(&self) -> Result<Windows, SystemError> {
        Err(SystemError::Denied)
    }

    fn read(&self, _: &Place) -> Result<Reading, SystemError> {
        Err(SystemError::Denied)
    }

    fn time_zone_name(&self, id: &str) -> Option<String> {
        (id == "Tokyo Standard Time").then(|| "(UTC+09:00)\nTokio".to_owned())
    }

    fn write(&mut self, _: &Place, _: &State) -> Result<(), SystemError> {
        Err(SystemError::Denied)
    }
}

#[test]
fn catalog_and_windows_give_words_for_people() {
    let mut catalog = real_catalog();
    catalog.push(invented_service(true));
    let words = Words {
        catalog: &catalog,
        system: &Tokyo,
    };
    let help = Place::Registry {
        hive: Hive::LocalMachine,
        key: r"software\policies\microsoft\windows nt\terminal services".to_owned(),
        value: "FALLOWTOGETHELP".to_owned(),
    };
    let number = |n| State::Registry(Some(RegistryData::Dword(n)));
    let told = |from: &State, to: &State| words.describe(&help, from, to).remove(0);
    assert_eq!(
        told(&State::Registry(None), &number(0)),
        "Pomoc na diaľku: rozhoduje Windows → zakázaná"
    );
    // neznámy údaj ani iný typ sa nedomýšľa
    assert_eq!(
        told(&number(7), &number(1)),
        "Pomoc na diaľku: 7 → povolená"
    );
    assert_eq!(
        told(&text("0"), &number(0)),
        "Pomoc na diaľku: „0“ → zakázaná"
    );

    let zone = |id: &str| {
        State::TimeZone(TimeZoneState {
            id: id.to_owned(),
            automatic_daylight_saving: true,
        })
    };
    assert_eq!(
        words.describe(&Place::TimeZone, &zone("Tokyo Standard Time"), &zone("Iné")),
        ["časové pásmo: (UTC+09:00) Tokio → Iné"]
    );
    let beh = words.describe(
        &Place::Service("vymyslena".to_owned()),
        &service(ServiceStart::Disabled, true),
        &service(ServiceStart::Disabled, false),
    );
    assert_eq!(beh, ["služba Vymyslená, beh: beží → zastavená"]);
}

#[test]
fn technical_name_leads_to_the_exact_place() {
    let catalog = real_catalog();
    let of = |id: &str| -> Vec<String> {
        let setting = catalog.iter().find(|s| s.id == id).unwrap();
        setting.operations.iter().filter_map(technical).collect()
    };
    assert_eq!(
        of("pocitac.pomoc-na-dialku"),
        [
            r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services\fAllowToGetHelp = 0 (REG_DWORD)"
        ]
    );
    assert_eq!(of("pocitac.vzdialeny-register"), ["služba RemoteRegistry"]);
    assert_eq!(
        of("pocitac.casove-pasmo"),
        ["časové pásmo Central Europe Standard Time"]
    );
    assert!(of("konto.pripony-suborov").is_empty());
}

#[test]
fn present_values_are_shown_without_a_change() {
    let system = &Memory::new(Vec::new());
    let words = Words {
        catalog: &[],
        system,
    };
    let values = |place: &Place, state: &State| -> Vec<String> {
        let values = words.values(place, state).into_iter();
        values
            .map(|(name, value)| format!("{name} = {value}"))
            .collect()
    };
    let plans = power(&[(BALANCED, 300, None), (SAVER, 0, None)]);
    assert_eq!(
        values(&power_place(SCREEN), &plans),
        ["vypnutie obrazovky v sieti = nikdy / po 5 min"]
    );
    let zone = State::TimeZone(TimeZoneState {
        id: "UTC".to_owned(),
        automatic_daylight_saving: true,
    });
    assert_eq!(
        values(&Place::TimeZone, &zone),
        ["časové pásmo = UTC", "automatický letný čas = zapnuté"]
    );
    assert_eq!(values(&value(), &text("a")), ["Vzor = „a“"]);
}
