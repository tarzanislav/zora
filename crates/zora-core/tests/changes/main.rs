//! Skúšky plánu, vykonania a vrátenia na napodobnenom počítači.

mod describe;
mod every_setting;
mod failures;
mod files;
mod memory;
mod records;

use std::collections::BTreeMap;

use zora_core::apply::{Applied, Outcome, apply};
use zora_core::catalog::{ServiceStart, Setting, embedded, load};
use zora_core::record::Record;
use zora_core::revert::{RevertOutcome, revert};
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
        r#"{{ "format": 1, "settings": [{{
        "id": "skuska.prva", "name": "Vymyslené", "description": "Iba na skúšku.",
        "side_effect": "Žiadny.", "restart": "none", "scope": "computer",
        "editions": ["education"], "min_build": 22000,
        "sources": ["https://learn.microsoft.com/en-us/windows/priklad"],
        "documented": true, "reversible": true, "weakens_security": false,
        "operations": [{operations}] }}] }}"#
    );
    load([("skuska.json", text.as_str())])
        .expect("vymyslené nastavenie")
        .remove(0)
}

/// Služba, ktorá sa zakáže a podľa `stop` aj zastaví.
fn invented_service(stop: bool) -> Setting {
    invented(&format!(
        r#"{{ "service": {{ "name": "Vymyslena", "start": "disabled", "stop": {stop} }} }}"#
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

/// Vykoná nastavenia a vráti výsledky aj záznam.
fn run<'a>(system: &mut Memory, settings: &[&'a Setting]) -> (Vec<Applied<'a>>, Record) {
    let mut record = Record::default();
    let results = apply(system, settings, &mut record, &mut |_| Ok(()), &mut |_| {});
    (results, record)
}

fn outcome(system: &mut Memory, setting: &Setting) -> (Outcome, Record) {
    let (mut results, record) = run(system, &[setting]);
    (results.remove(0).outcome, record)
}

fn undo(system: &mut Memory, catalog: &[Setting], record: &Record) -> Vec<RevertOutcome> {
    revert(system, catalog, record, &mut |_| {})
        .into_iter()
        .map(|r| r.outcome)
        .collect()
}

fn real_catalog() -> Vec<Setting> {
    embedded().expect("zabudovaný katalóg")
}
