//! Práca jednej časti programu: okno takto mení konto, skrytá časť počítač.

use std::io;

use zora_core::apply::{Outcome, apply};
use zora_core::catalog::{Scope, Setting};
use zora_core::plan::{Status, plan};
use zora_core::record::{Change, ComputerRun, Record};
use zora_core::revert::{RevertOutcome, preview, revert};
use zora_core::system::System;

use crate::protocol::{Reply, SetReport, SetResult, UndoReport, UndoResult};
use crate::{Records, begin};

/// Jeden nový beh jednej časti programu. Bez záznamu sa nič nezmení a po behu, ktorý nič nezmenil,
/// záznam neostane.
pub(crate) struct Run<'a> {
    records: &'a dyn Records,
    /// Obsadí sa, až keď ho treba.
    number: Option<Result<u64, String>>,
    record: Record,
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        if let (true, Some(Ok(number))) = (self.record.entries.is_empty(), &self.number) {
            let _ = self.records.remove(*number);
        }
    }
}

impl<'a> Run<'a> {
    pub(crate) fn new(records: &'a dyn Records) -> Self {
        Self {
            records,
            number: None,
            record: Record::default(),
        }
    }

    pub(crate) fn number(&mut self) -> Result<u64, String> {
        let begin = || begin(self.records);
        self.number.get_or_insert_with(begin).clone()
    }

    /// Zapíše, ako je na tom posledný záznam počítača voči tomuto behu konta.
    pub(crate) fn relate(&mut self, computer: Option<ComputerRun>) {
        self.record.computer = computer;
        if let (false, Some(Ok(number))) = (self.record.entries.is_empty(), &self.number) {
            // Keby sa to nepodarilo, vrátia sa konto a počítač ako dva behy.
            let _ = self.records.save(*number, &self.record);
        }
    }

    /// Nastaví voľby jednu po druhej. Keď sa správa nedá doručiť, ďalšiu už nezačne. `programs` hovorí, že
    /// po nich sa budú ešte inštalovať programy.
    pub(crate) fn set(
        &mut self,
        system: &mut dyn System,
        scope: Scope,
        settings: &[&Setting],
        programs: bool,
        sink: &mut dyn FnMut(Reply) -> io::Result<()>,
    ) -> io::Result<()> {
        if settings.is_empty() {
            return Ok(());
        }
        let number = self.number();
        let (records, record) = (self.records, &mut self.record);
        let mut save = |record: &Record| records.save(number.clone()?, record);
        for setting in settings {
            sink(Reply::Started(setting.id.clone()))?;
            if setting.is_restore_point() && !programs && !will_change(system, settings) {
                sink(needless(setting))?;
                continue;
            }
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
}

/// Či treba naozaj nastaviť aspoň jednu voľbu okrem bodu obnovenia.
fn will_change(system: &dyn System, settings: &[&Setting]) -> bool {
    let others = settings
        .iter()
        .filter(|setting| !setting.is_restore_point());
    let items = plan(system, others.copied());
    (items.iter()).any(|item| matches!(item.status, Status::Change(_)))
}

/// Bod obnovenia v behu, ktorý počítač nemení, by bol iba strata miesta a času.
pub(crate) fn needless(point: &Setting) -> Reply {
    let reason = "počítač sa v tomto behu nemení, bod obnovenia netreba".to_owned();
    Reply::Set(SetResult {
        setting: point.id.clone(),
        report: SetReport::NotApplicable(reason),
        left_out: Vec::new(),
    })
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
        RevertOutcome::NotStarted(reason) => UndoReport::NotStarted(reason.clone()),
        RevertOutcome::AlreadyOriginal => UndoReport::AlreadyOriginal,
        RevertOutcome::ChangedByOther { now } => UndoReport::ChangedByOther(now.clone()),
        RevertOutcome::Absent(reason) => UndoReport::Absent(reason.clone()),
        RevertOutcome::Rejected(reason) => UndoReport::Rejected((*reason).to_owned()),
        RevertOutcome::Failed(reason) => UndoReport::Failed(reason.clone()),
    }
}

/// Vráti celý beh a zmaže jeho záznam, keď je s ním hotovo alebo ho človek chce uzavrieť (`close`) aj
/// s tým, čo sa vrátiť nedá. Na rozdiel od [`Run::set`] dobehne, aj keď ho už nikto nepočúva: napoly
/// vrátený beh je horší než vrátený celý.
pub(crate) fn undo(
    system: &mut dyn System,
    scope: Scope,
    catalog: &[Setting],
    records: &dyn Records,
    (number, record): &(u64, Record),
    close: bool,
    sink: &mut dyn FnMut(Reply),
) -> Result<(), String> {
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
    if settled || close {
        records.remove(*number)?;
    }
    Ok(())
}
