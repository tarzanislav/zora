//! Práca jednej časti programu: okno takto mení konto, skrytá časť počítač.

use std::io;

use zora_core::apply::{Outcome, apply};
use zora_core::catalog::{Scope, Setting};
use zora_core::record::{Change, Record};
use zora_core::revert::{RevertOutcome, preview, revert};
use zora_core::system::System;

use crate::Records;
use crate::protocol::{Reply, SetReport, SetResult, UndoReport, UndoResult};

/// Kam sa ukladá záznam behu, alebo prečo sa nedá. Bez záznamu sa nič nezmení.
pub(crate) type Target<'a> = Result<(&'a dyn Records, u64), String>;

/// Nastaví voľby jednu po druhej. Keď sa správa nedá doručiť, ďalšiu už nezačne.
pub(crate) fn set(
    system: &mut dyn System,
    scope: Scope,
    settings: &[&Setting],
    target: &Target<'_>,
    record: &mut Record,
    sink: &mut dyn FnMut(Reply) -> io::Result<()>,
) -> io::Result<()> {
    let mut save = |record: &Record| match target {
        Ok((records, number)) => records.save(*number, record),
        Err(reason) => Err(reason.clone()),
    };
    for setting in settings {
        sink(Reply::Started(setting.id.clone()))?;
        for result in apply(system, scope, &[*setting], record, &mut save, &mut |_| {}) {
            let report = match result.outcome {
                Outcome::Changed => {
                    let entry = record.entries.last();
                    SetReport::Changed(entry.map_or(Vec::new(), |entry| entry.changes.clone()))
                }
                Outcome::AlreadySet => SetReport::AlreadySet,
                Outcome::NotApplicable(reason) => SetReport::NotApplicable(reason.to_string()),
                Outcome::Unknown(reason) => SetReport::Unknown(reason),
                Outcome::Failed { reason, restored } => SetReport::Failed { reason, restored },
            };
            sink(Reply::Set(SetResult {
                setting: setting.id.clone(),
                report,
                left_out: result.left_out,
            }))?;
        }
    }
    Ok(())
}

/// Čo by [`undo`] urobil. Iba číta.
pub(crate) fn preview_undo(
    system: &dyn System,
    scope: Scope,
    catalog: &[Setting],
    record: &Record,
) -> Vec<UndoResult> {
    let entries = record.entries.iter().rev();
    let changes = entries.flat_map(|entry| entry.changes.iter().rev());
    let results = preview(system, scope, catalog, record);
    let results = results
        .iter()
        .zip(changes)
        .map(|(result, change)| UndoResult {
            setting: result.setting.to_owned(),
            change: change.clone(),
            report: undo_report(&result.outcome),
        });
    results.collect()
}

fn undo_report(outcome: &RevertOutcome) -> UndoReport {
    match outcome {
        RevertOutcome::Restored => UndoReport::Restored,
        RevertOutcome::AlreadyOriginal => UndoReport::AlreadyOriginal,
        RevertOutcome::ChangedByOther { now } => UndoReport::ChangedByOther(now.clone()),
        RevertOutcome::Rejected(reason) => UndoReport::Rejected((*reason).to_owned()),
        RevertOutcome::Failed(reason) => UndoReport::Failed(reason.clone()),
    }
}

/// Vráti celý záznam a povie, či je s ním hotovo. Na rozdiel od [`set`] dobehne, aj keď ho už
/// nikto nepočúva: napoly vrátený beh je horší než vrátený celý.
pub(crate) fn undo(
    system: &mut dyn System,
    scope: Scope,
    catalog: &[Setting],
    record: &Record,
    sink: &mut dyn FnMut(Reply),
) -> bool {
    let entries = record.entries.iter().rev();
    let changes: Vec<&Change> = entries.flat_map(|e| e.changes.iter().rev()).collect();
    let mut settled = true;
    revert(system, scope, catalog, record, &mut |step| {
        let (Some(result), Some(change)) = (step.result, changes.get(step.index)) else {
            return sink(Reply::Started(step.setting.to_owned()));
        };
        let report = undo_report(&result.outcome);
        settled &= report.is_settled();
        sink(Reply::Undone(UndoResult {
            setting: step.setting.to_owned(),
            change: (*change).clone(),
            report,
        }));
    });
    settled
}
