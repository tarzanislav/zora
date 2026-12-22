//! Podvrhnutý a poškodený záznam.

use zora_core::catalog::{RegistryData, ServiceStart};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::state::{Place, State};

use crate::memory::Memory;
use crate::{
    BALANCED, find, invented_service, outcome, places, power, real_catalog, service, undo,
};

const ID: &str = "pocitac.edge-na-pozadi";

/// Skutočný záznam po nastavení Edge, na počítači bez oboch hodnôt.
fn edge_record() -> (Memory, String) {
    let catalog = real_catalog();
    let mut system = Memory::new(vec![]);
    let (_, record) = outcome(&mut system, find(&catalog, ID));
    (system, record.to_json().unwrap())
}

/// Zmení v zázname jednu vec a overí, že položka sa odmietne bez jediného zápisu.
#[track_caller]
fn forged(from: &str, to: &str) {
    let (mut system, text) = edge_record();
    assert!(text.contains(from), "v zázname chýba {from}: {text}");
    let record = Record::from_json(&text.replace(from, to)).expect("tvar záznamu je správny");
    let writes = system.writes();
    let undone = undo(&mut system, &real_catalog(), &record);
    assert_eq!(undone.len(), 2);
    assert!(
        undone
            .iter()
            .all(|o| matches!(o, RevertOutcome::Rejected(_))),
        "{undone:?}"
    );
    assert_eq!(system.writes(), writes);
}

#[test]
fn unknown_setting_is_rejected() {
    forged(ID, "pocitac.vymyslene");
    // existujúce nastavenie, ktorému však miesto nepatrí
    forged(ID, "pocitac.casove-pasmo");
}

#[test]
fn foreign_place_is_rejected() {
    forged(r"Microsoft\\Edge", r"Microsoft\\Edge\\WebView2");
    forged(
        r"SOFTWARE\\Policies\\Microsoft\\Edge",
        r"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
    );
    forged("HKLM", "HKCU");
    forged("Enabled", "Podvrh");
}

#[test]
fn foreign_type_is_rejected() {
    let original = r#""original": {
            "registry": null
          }"#;
    forged(original, r#""original": { "registry": { "string": "x" } }"#);
    forged(original, r#""original": { "switch": true }"#);
    let applied = r#""applied": {
            "registry": {
              "dword": 0
            }
          }"#;
    forged(applied, r#""applied": { "registry": { "qword": 0 } }"#);
    // ZORA nikdy nenastavuje „neexistuje“
    forged(applied, r#""applied": { "registry": null }"#);
}

#[test]
fn one_forged_change_does_not_stop_the_honest_ones() {
    let (mut system, text) = edge_record();
    let text = text.replace("StartupBoostEnabled", "Podvrh");
    let record = Record::from_json(&text).unwrap();
    let undone = undo(&mut system, &real_catalog(), &record);
    assert!(matches!(
        undone[..],
        [RevertOutcome::Rejected(_), RevertOutcome::Restored]
    ));
}

#[test]
fn write_goes_to_the_place_from_the_catalog_not_from_the_record() {
    let (mut system, text) = edge_record();
    // Pre Windows to isté miesto; zapísať sa má pod názvom z katalógu.
    let text = text.replace("BackgroundModeEnabled", "backgroundmodeENABLED");
    let record = Record::from_json(&text).unwrap();
    let undone = undo(&mut system, &real_catalog(), &record);
    assert!(undone.iter().all(|o| *o == RevertOutcome::Restored));
    let catalog = real_catalog();
    let all = places(find(&catalog, ID));
    assert!(all.iter().all(|p| system.get(p).is_none()));
}

#[test]
fn parts_the_setting_does_not_manage_cannot_be_smuggled_in() {
    // Nastavenie službu iba zakáže, záznam ju chce aj spustiť.
    let setting = invented_service(false);
    let place = places(&setting)[0].clone();
    let mut system = Memory::new(vec![(place, service(ServiceStart::Automatic, true))]);
    let (_, mut record) = outcome(&mut system, &setting);
    record.entries[0].changes[0].original = service(ServiceStart::Automatic, true);
    let undone = undo(&mut system, &[setting], &record);
    assert!(matches!(undone[..], [RevertOutcome::Rejected(_)]));

    // Plán napájania navyše, prípadne niečo, čo ani nie je GUID.
    let catalog = real_catalog();
    let setting = find(&catalog, "pocitac.veko-tlacidlo");
    let computer = places(setting)
        .into_iter()
        .map(|p| (p, power(&[(BALANCED, 2, Some(2))])));
    let mut system = Memory::new(computer.collect());
    let (_, good) = outcome(&mut system, setting);
    for plan in ["00000000-0000-0000-0000-0000000000ff", "podvrh"] {
        let mut record = good.clone();
        for change in &mut record.entries[0].changes {
            change.original = power(&[(BALANCED, 2, Some(2)), (plan, 2, Some(2))]);
        }
        let undone = undo(&mut system, &catalog, &record);
        assert!(
            undone
                .iter()
                .all(|o| matches!(o, RevertOutcome::Rejected(_)))
        );
    }
}

#[test]
fn irreversible_setting_and_foreign_scope_are_rejected() {
    let (mut system, text) = edge_record();
    let record = Record::from_json(&text).unwrap();
    let mut catalog = real_catalog();
    for setting in &mut catalog {
        setting.reversible = false;
    }
    let undone = undo(&mut system, &catalog, &record);
    assert!(
        undone
            .iter()
            .all(|o| matches!(o, RevertOutcome::Rejected(_)))
    );

    // Okno dostane iba nastavenia konta, takže nastavenie počítača vrátiť nesmie.
    let mut catalog = real_catalog();
    catalog.retain(|s| s.id.starts_with("konto."));
    let undone = undo(&mut system, &catalog, &record);
    assert!(
        undone
            .iter()
            .all(|o| matches!(o, RevertOutcome::Rejected(_)))
    );
}

#[test]
fn overlong_or_broken_text_is_neither_recorded_nor_restored() {
    let setting = crate::invented(
        r#"{ "registry": { "hive": "HKLM", "key": "SYSTEM\\CurrentControlSet\\Control\\Priklad",
            "value": "Vzor", "data": { "string": "nové" }, "label": "vzor", "unset": "nič",
            "states": [{ "data": { "string": "nové" }, "text": "po novom" }] } }"#,
    );
    let place = &places(&setting)[0];
    let text = |t: &str| State::Registry(Some(RegistryData::String(t.to_owned())));
    for bad in ["a\0b".to_owned(), "a".repeat(40_000)] {
        let mut system = Memory::new(vec![(place.clone(), text(&bad))]);
        let (_, record) = outcome(&mut system, &setting);
        assert_eq!((system.writes(), record.entries.len()), (0, 0));

        let mut system = Memory::new(vec![(place.clone(), text("staré"))]);
        let (_, mut record) = outcome(&mut system, &setting);
        record.entries[0].changes[0].original = text(&bad);
        let undone = undo(&mut system, std::slice::from_ref(&setting), &record);
        assert!(matches!(undone[..], [RevertOutcome::Rejected(_)]));
    }
}

#[test]
fn damaged_record_is_not_read() {
    let (_, good) = edge_record();
    assert!(Record::from_json(&good).is_ok());
    for (from, to) in [
        (r#""entries""#, r#""x": 1, "entries""#),
        (r#""setting""#, r#""x": 1, "setting""#),
        (r#""place""#, r#""x": 1, "place""#),
        (r#""hive""#, r#""x": 1, "hive""#),
        (r#""dword": 0"#, r#""dword": 0, "x": 1"#),
        (r#""dword": 0"#, r#""dword": -1"#),
        (r#""dword": 0"#, r#""binary": 0"#),
        (r#""setting": "pocitac.edge-na-pozadi","#, ""),
    ] {
        assert!(good.contains(from), "{from}");
        let error = Record::from_json(&good.replacen(from, to, 1)).unwrap_err();
        assert!(error.contains("nedá prečítať"), "{error}");
    }
    let cut = &good[..good.len() / 2];
    assert!(Record::from_json(cut).is_err());
    assert!(Record::from_json("").is_err());
    let newer = good.replace(r#""format": 1"#, r#""format": 2, "nove": true"#);
    let error = Record::from_json(&newer).unwrap_err();
    assert!(error.contains("verzia záznamu 2"), "{error}");
}

#[test]
fn missing_optional_part_is_an_error_not_a_silent_none() {
    let change = |values: &str| {
        format!(
            r#"{{ "format": 1, "entries": [{{ "setting": "a.b", "changes": [{{
                "place": {{ "service": "Vymyslena" }},
                "original": {{ "service": {{ {values} }} }},
                "applied": {{ "power": {{}} }} }}] }}] }}"#
        )
    };
    assert!(Record::from_json(&change(r#""start": "manual", "running": null"#)).is_ok());
    let error = Record::from_json(&change(r#""start": "manual""#)).unwrap_err();
    assert!(error.contains("running"), "{error}");
}

#[test]
fn record_keeps_every_kind_of_place() {
    let catalog = real_catalog();
    let mut record = Record::default();
    for operation in catalog.iter().flat_map(|s| &s.operations) {
        let place = operation.place().unwrap();
        record.entries.push(zora_core::record::Entry {
            setting: "a.b".to_owned(),
            changes: vec![zora_core::record::Change {
                place,
                original: State::Switch(true),
                applied: State::Registry(Some(RegistryData::Qword(u64::MAX))),
            }],
        });
    }
    record.entries[0].changes[0].place = Place::Service("Vymyslena".to_owned());
    let back = Record::from_json(&record.to_json().unwrap()).unwrap();
    assert_eq!(back, record);
}
