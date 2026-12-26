//! Skúšky plánu, vykonania a vrátenia na napodobnenom počítači.

mod browsers;
mod describe;
mod drive;
mod every_setting;
mod failures;
mod files;
mod memory;
mod names;
mod records;
mod restore_point;
mod samples;
mod secret;
mod smb1;
mod sounds;
mod startup;

use std::collections::BTreeMap;

use zora_core::apply::{Applied, Outcome, apply};
use zora_core::catalog::{Scope, ServiceStart, Setting, embedded, load};
use zora_core::record::Record;
use zora_core::restore_point::Protection;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::smb1::{Part, Smb1};
use zora_core::state::{Place, PowerValues, ServiceState, State};

use memory::Memory;

const BALANCED: &str = "00000000-0000-0000-0000-0000000000a1";
const SAVER: &str = "00000000-0000-0000-0000-0000000000a2";

fn find<'a>(catalog: &'a [Setting], id: &str) -> &'a Setting {
    catalog.iter().find(|s| s.id == id).expect("nastavenie")
}

fn places(setting: &Setting) -> Vec<Place> {
    setting
        .operations
        .iter()
        .map(|o| o.place().expect("miesto"))
        .collect()
}

/// Vymyslené nastavenie počítača so zadanými operáciami.
fn invented(operations: &str) -> Setting {
    let text = format!(
        r#"{{ "format": 1,
        "groups": [{{ "id": "vymyslena", "name": "Vymyslená" }}], "settings": [{{
        "id": "skuska.prva", "group": "vymyslena", "recommended": true, "name": "Vymyslené", "description": "Iba na skúšku.",
        "side_effect": "Žiadny.", "restart": "none", "scope": "computer",
        "editions": ["education"], "min_build": 22000,
        "sources": ["https://learn.microsoft.com/en-us/windows/priklad"],
        "documented": true, "reversible": true, "weakens_security": false,
        "operations": [{operations}] }}] }}"#
    );
    load([("skuska.json", text.as_str())])
        .expect("vymyslené nastavenie")
        .settings
        .remove(0)
}

/// Služba, ktorá sa zakáže a podľa `stop` aj zastaví.
fn invented_service(stop: bool) -> Setting {
    invented(&format!(
        r#"{{ "service": {{ "label": "Vymyslená", "name": "Vymyslena", "start": "disabled", "stop": {stop} }} }}"#
    ))
}

fn service(start: ServiceStart, running: bool) -> State {
    State::Service(ServiceState {
        start,
        running: Some(running),
    })
}

fn power(values: &[(&str, u32, Option<u32>)]) -> State {
    let plans: BTreeMap<_, _> = values
        .iter()
        .map(|(plan, ac, dc)| {
            let values = PowerValues {
                ac: Some(*ac),
                dc: *dc,
            };
            ((*plan).to_owned(), values)
        })
        .collect();
    State::Power(plans)
}

fn protection(on: bool, point: Option<bool>) -> State {
    State::RestorePoint(Protection { on, point })
}

fn smb1(parts: &[Part]) -> State {
    State::Smb1(Smb1(parts.iter().copied().collect()))
}

/// Vykoná nastavenia počítača aj konta a vráti výsledky aj záznam.
fn run<'a>(system: &mut Memory, settings: &[&'a Setting]) -> (Vec<Applied<'a>>, Record) {
    let mut record = Record::default();
    let results = settings
        .iter()
        .flat_map(|setting| {
            let mut save = |_: &Record| Ok(());
            let (scope, one) = (setting.scope, &[*setting]);
            apply(system, scope, one, &mut record, &mut save, &mut |_| {})
        })
        .collect();
    (results, record)
}

fn outcome(system: &mut Memory, setting: &Setting) -> (Outcome, Record) {
    let (mut results, record) = run(system, &[setting]);
    (results.remove(0).outcome, record)
}

/// Vráti celý záznam, každú položku za tú časť programu, ktorej patrí.
fn undo(system: &mut Memory, catalog: &[Setting], record: &Record) -> Vec<RevertOutcome> {
    let mut outcomes = Vec::new();
    for entry in record.entries.iter().rev() {
        let setting = catalog.iter().find(|s| s.id == entry.setting);
        let scope = setting.map_or(Scope::Computer, |setting| setting.scope);
        let mut one = Record::default();
        one.entries.push(entry.clone());
        let results = revert(system, scope, catalog, &one, &mut |_| {});
        outcomes.extend(results.into_iter().map(|r| r.outcome));
    }
    outcomes
}

/// Zabudovaný katalóg s vyplnenými textami, aby každá voľba niečo menila.
fn real_catalog() -> Vec<Setting> {
    let settings = embedded().expect("zabudovaný katalóg").settings;
    let example = |setting: Setting| {
        if setting.drive_example().is_some() {
            return setting.with_drive(&drive::example());
        }
        let text = setting.field().map(|field| field.example.clone());
        setting.filled(text.as_deref()).expect("príklad")
    };
    settings.into_iter().map(example).collect()
}
