//! Vykonanie: ulož pôvodný stav → zapíš → prečítaj späť a over.

use crate::Progress;
use crate::catalog::{Scope, Setting};
use crate::plan::{NotApplicable, Status, examine};
use crate::record::{Change, Entry, Record};
use crate::system::{Failure, System, change, put_back};

/// Prečo jedna časť programu nevykoná nastavenie druhej.
pub(crate) const OTHER_PART: &str = "nastavenie patrí druhej časti programu";

/// Ako dopadla jedna voľba.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied<'a> {
    /// Nastavenie z katalógu.
    pub setting: &'a Setting,
    /// Výsledok.
    pub outcome: Outcome,
    /// Dôvody, prečo sa niektoré časti vynechali.
    pub left_out: Vec<String>,
}

/// Výsledok voľby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Zmenené a overené.
    Changed,
    /// Už bolo nastavené, nič sa nezapísalo.
    AlreadySet,
    /// Tohto počítača sa netýka.
    NotApplicable(NotApplicable),
    /// Stav sa nedal zistiť, nič sa nezapísalo.
    Unknown(String),
    /// Nepodarilo sa.
    Failed {
        /// Dôvod.
        reason: String,
        /// Či je všetko tak ako predtým. Ak nie, položka ostáva v zázname a dá sa vrátiť neskôr.
        restored: bool,
    },
}

/// Vykoná vybrané nastavenia. Chyba v jednom nezastaví ostatné.
///
/// `scope` hovorí, ktorá časť programu volá: skrytá časť s právami správcu smie meniť iba počítač,
/// okno iba konto. Nastavenie druhej časti sa odmietne a nič sa preň ani neprečíta.
///
/// Stav sa číta znova tesne pred zápisom, lebo od ukázania plánu sa mohol zmeniť. `save` má záznam
/// trvalo uložiť a volá sa pred každou zmenou: keby program alebo počítač uprostred spadol,
/// pôvodný stav je už zapísaný. Ak sa záznam uložiť nedá, voľba sa nevykoná.
pub fn apply<'a>(
    system: &mut dyn System,
    scope: Scope,
    settings: &[&'a Setting],
    record: &mut Record,
    save: &mut dyn FnMut(&Record) -> Result<(), String>,
    progress: &mut dyn FnMut(Progress<'_, Applied<'a>>),
) -> Vec<Applied<'a>> {
    let windows = system.windows();
    let mut results = Vec::with_capacity(settings.len());
    for (index, setting) in settings.iter().enumerate() {
        let mut report = |result: Option<&Applied<'a>>| {
            progress(Progress {
                index,
                total: settings.len(),
                setting: &setting.id,
                result,
            });
        };
        report(None);
        let applied = if setting.scope == scope {
            let item = examine(system, &windows, setting);
            let outcome = match item.status {
                Status::Change(changes) => perform(system, setting, changes, record, save),
                Status::AlreadySet => Outcome::AlreadySet,
                Status::NotApplicable(reason) => Outcome::NotApplicable(reason),
                Status::Unknown(reason) => Outcome::Unknown(reason),
            };
            Applied {
                setting,
                outcome,
                left_out: item.left_out,
            }
        } else {
            Applied {
                setting,
                outcome: Outcome::Failed {
                    reason: OTHER_PART.to_owned(),
                    restored: true,
                },
                left_out: Vec::new(),
            }
        };
        report(Some(&applied));
        results.push(applied);
    }
    results
}

fn perform(
    system: &mut dyn System,
    setting: &Setting,
    changes: Vec<Change>,
    record: &mut Record,
    save: &mut dyn FnMut(&Record) -> Result<(), String>,
) -> Outcome {
    let entry = Entry {
        setting: setting.id.clone(),
        changes,
    };
    record.entries.push(entry);
    if let Err(reason) = save(record) {
        record.entries.pop();
        return Outcome::Failed {
            reason: format!("záznam na vrátenie sa nedá uložiť: {reason}"),
            restored: true,
        };
    }
    let changes = record.entries.last().map_or(&[][..], |e| &e.changes);
    match write_all(system, changes) {
        Ok(()) => Outcome::Changed,
        Err(Failure { reason, restored }) => {
            if restored {
                record.entries.pop();
                // Keby sa uloženie nepodarilo, v zázname ostane položka navyše. Neškodí:
                // vrátenie zistí, že pôvodný stav už platí.
                let _ = save(record);
            }
            Outcome::Failed { reason, restored }
        }
    }
}

/// Zapíše všetky zmeny jednej voľby. Ak niektorá zlyhá, vráti aj tie pred ňou.
fn write_all(system: &mut dyn System, changes: &[Change]) -> Result<(), Failure> {
    for (count, step) in changes.iter().enumerate() {
        if let Err(mut failure) = change(system, &step.place, &step.original, &step.applied) {
            for done in changes.iter().take(count).rev() {
                failure.restored &= put_back(system, &done.place, &done.original);
            }
            return Err(failure);
        }
    }
    Ok(())
}
