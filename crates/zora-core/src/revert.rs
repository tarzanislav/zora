//! Vrátenie zmien podľa záznamu.
//!
//! Záznamu sa neverí. Miesto zápisu sa berie z katalógu, zo záznamu iba pôvodná hodnota, a aj tá
//! musí mať typ a tvar, aký operácia v katalógu pripúšťa.

use crate::Progress;
use crate::apply::OTHER_PART;
use crate::catalog::{Scope, Setting};
use crate::record::{Change, Entry, Record};
use crate::startup::find;
use crate::state::{Place, ServiceState, State};
use crate::system::{Reading, System, change};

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
    /// Pôvodný spôsob spúšťania služby platí, ale spustiť sa ju nepodarilo. Text je dôvod.
    NotStarted(String),
    /// Pôvodný stav už platil, nič sa nezapísalo.
    AlreadyOriginal,
    /// Medzitým to zmenil niekto iný na `now`; ZORA to neprepísala.
    ChangedByOther {
        /// Dnešný stav.
        now: State,
    },
    /// Na počítači to už nie je alebo to teraz určuje niekto iný, napríklad správca domény. Text je
    /// dôvod.
    Absent(String),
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
    let mut stuck = None;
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
            // Disk, ktorý sa nepodarilo odpojiť, svoje údaje ešte potrebuje.
            Ok(Place::NetworkLogin(_)) if stuck == Some(entry) => {
                RevertOutcome::Failed("ostávajú, kým je disk pripojený".to_owned())
            }
            Ok(place) => revert_one(system, &place, step),
            Err(reason) => RevertOutcome::Rejected(reason),
        };
        if let (Place::NetworkDrive(_), RevertOutcome::Failed(_)) = (&step.place, &outcome) {
            stuck = Some(entry);
        }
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

/// Čo by [`revert`] urobil: rovnaké výsledky v rovnakom poradí, keby sa každý zápis podaril.
/// Iba číta.
pub fn preview<'a>(
    system: &dyn System,
    scope: Scope,
    catalog: &[Setting],
    record: &'a Record,
) -> Vec<Reverted<'a>> {
    let entries = record.entries.iter().rev();
    let steps = entries.flat_map(|entry| entry.changes.iter().rev().map(move |step| (entry, step)));
    let results = steps.map(|(entry, step)| Reverted {
        setting: &entry.setting,
        place: &step.place,
        outcome: match permitted_place(scope, catalog, entry, step) {
            Ok(place) => match compare(system, &place, step) {
                Ok(_) => RevertOutcome::Restored,
                Err(outcome) => outcome,
            },
            Err(reason) => RevertOutcome::Rejected(reason),
        },
    });
    results.collect()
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
    let setting = find(catalog, &entry.setting).ok_or("také nastavenie v katalógu nie je")?;
    if setting.scope != scope {
        return Err(OTHER_PART);
    }
    if !setting.reversible {
        return Err("toto nastavenie sa vrátiť nedá");
    }
    let (operation, place) = setting
        .operations
        .iter()
        .find_map(|operation| Some((operation, operation.recorded_place(&step.place)?)))
        .ok_or("nastavenie v katalógu toto miesto nemení")?;
    let same_parts = step.original.clone().limited_to(&step.applied) == step.original
        && step.applied.clone().limited_to(&step.original) == step.applied;
    if operation.goal(&step.original).is_none()
        || !operation.may_have_set(&step.applied)
        || !same_parts
    {
        return Err("hodnota v zázname nie je prípustná");
    }
    Ok(place)
}

fn revert_one(system: &mut dyn System, place: &Place, step: &Change) -> RevertOutcome {
    let (now, original) = match compare(system, place, step) {
        Ok(states) => states,
        Err(outcome) => return outcome,
    };
    // Služba sa nemusí dať spustiť. Spôsob spúšťania sa preto vráti zvlášť a prvý, aby ho taký
    // neúspech nezobral so sebou.
    let settings = match original {
        State::Service(ServiceState {
            start,
            running: Some(true),
        }) => State::Service(ServiceState {
            start,
            running: None,
        }),
        _ => original.clone(),
    };
    // Ak vrátenie zlyhá v polovici, `change` obnoví dnešný stav a dá sa to skúsiť znova.
    if let Err(failure) = change(system, place, &now, &settings) {
        return RevertOutcome::Failed(failure.reason);
    }
    if settings == original {
        return RevertOutcome::Restored;
    }
    match change(system, place, &settings, &original) {
        Ok(()) => RevertOutcome::Restored,
        Err(failure) => RevertOutcome::NotStarted(failure.reason),
    }
}

/// Dnešný stav a stav, ktorý sa má obnoviť, alebo výsledok, keď sa zapisovať nemá.
fn compare(
    system: &dyn System,
    place: &Place,
    step: &Change,
) -> Result<(State, State), RevertOutcome> {
    let now = match system.read(place) {
        Ok(Reading::Found(state)) => state.limited_to(&step.applied).returned(),
        Ok(Reading::Absent(reason)) => return Err(RevertOutcome::Absent(reason)),
        Err(error) => return Err(RevertOutcome::Failed(error.to_string())),
    };
    // Plán napájania mohol medzitým zaniknúť; vracia sa iba to, čo na počítači ešte je.
    let original = step.original.clone().returned().limited_to(&now);
    let applied = step.applied.clone().returned().limited_to(&now);
    if now == original {
        Err(RevertOutcome::AlreadyOriginal)
    } else if !now.is_made_of(&original, &applied) {
        Err(RevertOutcome::ChangedByOther { now })
    } else {
        Ok((now, original))
    }
}
