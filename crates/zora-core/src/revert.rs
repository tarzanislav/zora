//! Vrátenie zmien podľa záznamu.
//!
//! Záznamu sa neverí. Miesto zápisu sa berie z katalógu, zo záznamu iba pôvodná hodnota, a aj tá
//! musí mať typ a tvar, aký operácia v katalógu pripúšťa.

use crate::Progress;
use crate::apply::OTHER_PART;
use crate::catalog::{Scope, Setting};
use crate::record::{Change, Entry, Record};
use crate::state::{Place, State};
use crate::system::{System, change, observe};

/// Ako dopadlo vrátenie jedného miesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reverted<'a> {
    /// Označenie nastavenia zo záznamu.
    pub setting: &'a str,
    /// Miesto zo záznamu.
    pub place: &'a Place,
    /// Výsledok.
    pub outcome: RevertOutcome,
}

/// Výsledok vrátenia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevertOutcome {
    /// Pôvodný stav je obnovený a overený.
    Restored,
    /// Pôvodný stav už platil, nič sa nezapísalo.
    AlreadyOriginal,
    /// Medzitým to zmenil niekto iný na `now`; ZORA to neprepísala.
    ChangedByOther {
        /// Dnešný stav.
        now: State,
    },
    /// Položka nezodpovedá katalógu, preto sa nevykonala.
    Rejected(&'static str),
    /// Nepodarilo sa.
    Failed(String),
}

/// Vráti všetky zmeny zo záznamu v opačnom poradí. Chyba v jednej položke nezastaví ostatné.
///
/// `scope` hovorí, ktorá časť programu volá, rovnako ako pri [`crate::apply::apply`]. Položka druhej
/// časti sa odmietne.
pub fn revert<'a>(
    system: &mut dyn System,
    scope: Scope,
    catalog: &[Setting],
    record: &'a Record,
    progress: &mut dyn FnMut(Progress<'_, Reverted<'a>>),
) -> Vec<Reverted<'a>> {
    let total = record.entries.iter().map(|e| e.changes.len()).sum();
    let mut results = Vec::with_capacity(total);
    let steps = record
        .entries
        .iter()
        .rev()
        .flat_map(|entry| entry.changes.iter().rev().map(move |step| (entry, step)));
    for (index, (entry, step)) in steps.enumerate() {
        let mut report = |result: Option<&Reverted<'a>>| {
            progress(Progress {
                index,
                total,
                setting: &entry.setting,
                result,
            });
        };
        report(None);
        let outcome = match permitted_place(scope, catalog, entry, step) {
            Ok(place) => revert_one(system, &place, step),
            Err(reason) => RevertOutcome::Rejected(reason),
        };
        let reverted = Reverted {
            setting: &entry.setting,
            place: &step.place,
            outcome,
        };
        report(Some(&reverted));
        results.push(reverted);
    }
    results
}

/// Nájde v katalógu miesto, ktorého sa položka týka, a overí obe hodnoty.
///
/// Nastavená hodnota sa od dnešného katalógu líšiť smie, záznam mohla urobiť staršia ZORA.
fn permitted_place(
    scope: Scope,
    catalog: &[Setting],
    entry: &Entry,
    step: &Change,
) -> Result<Place, &'static str> {
    let setting = catalog
        .iter()
        .find(|setting| setting.id == entry.setting)
        .ok_or("také nastavenie v katalógu nie je")?;
    if setting.scope != scope {
        return Err(OTHER_PART);
    }
    if !setting.reversible {
        return Err("toto nastavenie sa vrátiť nedá");
    }
    let (operation, place) = setting
        .operations
        .iter()
        .filter_map(|operation| Some((operation, operation.place()?)))
        .find(|(_, place)| place.is_same(&step.place))
        .ok_or("nastavenie v katalógu toto miesto nemení")?;
    let same_parts = step.original.clone().limited_to(&step.applied) == step.original
        && step.applied.clone().limited_to(&step.original) == step.applied;
    if operation.goal(&step.original).is_none()
        || operation.goal(&step.applied).is_none()
        || step.applied == State::Registry(None)
        || !same_parts
    {
        return Err("hodnota v zázname nie je prípustná");
    }
    Ok(place)
}

fn revert_one(system: &mut dyn System, place: &Place, step: &Change) -> RevertOutcome {
    let now = match observe(system, place, &step.applied) {
        Ok(now) => now,
        Err(error) => return RevertOutcome::Failed(error.to_string()),
    };
    // Plán napájania mohol medzitým zaniknúť; vracia sa iba to, čo na počítači ešte je.
    let original = step.original.clone().limited_to(&now);
    let applied = step.applied.clone().limited_to(&now);
    if now == original {
        RevertOutcome::AlreadyOriginal
    } else if !now.is_made_of(&original, &applied) {
        RevertOutcome::ChangedByOther { now }
    } else {
        // Ak vrátenie zlyhá v polovici, `change` obnoví dnešný stav a dá sa to skúsiť znova.
        match change(system, place, &now, &original) {
            Ok(()) => RevertOutcome::Restored,
            Err(failure) => RevertOutcome::Failed(failure.reason),
        }
    }
}
