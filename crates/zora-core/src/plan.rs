//! Plán: čo by sa zmenilo. Iba číta, je to „Iba ukáž“.

use std::fmt;

use crate::catalog::{Edition, Operation, Setting, StartupOperation};
use crate::record::Change;
use crate::state::{Place, State};
use crate::system::{Reading, System, SystemError, Windows};

/// Jedna voľba v pláne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem<'a> {
    /// Nastavenie z katalógu.
    pub setting: &'a Setting,
    /// Čo sa s ním stane.
    pub status: Status,
    /// Dôvody, prečo sa niektoré časti vynechajú, hoci zvyšok nastavenia sa vykonať dá.
    pub left_out: Vec<String>,
}

/// Čo sa s voľbou stane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Zmení sa. Zoznam obsahuje iba tie miesta, ktoré ešte nie sú nastavené.
    Change(Vec<Change>),
    /// Netreba nič robiť.
    AlreadySet,
    /// Tohto počítača sa netýka.
    NotApplicable(NotApplicable),
    /// Dnešný stav sa nedá zistiť, preto sa nič nezmení.
    Unknown(String),
}

/// Prečo sa voľba počítača netýka.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotApplicable {
    /// Iná edícia; `None` je edícia, ktorú katalóg nepozná.
    Edition(Option<Edition>),
    /// Príliš stará zostava.
    Build {
        /// Zostava počítača.
        current: u32,
        /// Najnižšia potrebná.
        required: u32,
    },
    /// Na počítači nie je to, čo sa má nastaviť.
    Absent(String),
}

impl fmt::Display for NotApplicable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Edition(Some(edition)) => write!(f, "neplatí pre edíciu {edition}"),
            Self::Edition(None) => f.write_str("neplatí pre túto edíciu Windows"),
            Self::Build { current, required } => {
                write!(f, "treba zostavu Windows {required}, tu je {current}")
            }
            Self::Absent(reason) => f.write_str(reason),
        }
    }
}

/// Zostaví plán pre vybrané nastavenia v danom poradí.
pub fn plan<'a>(
    system: &dyn System,
    settings: impl IntoIterator<Item = &'a Setting>,
) -> Vec<PlanItem<'a>> {
    let windows = system.windows();
    settings
        .into_iter()
        .map(|setting| examine(system, &windows, setting))
        .collect()
}

/// Dnešný stav miest, ktorých sa voľba týka, iba v častiach, ktoré mení. Čo sa nedá prečítať, chýba.
pub fn current(system: &dyn System, setting: &Setting) -> Vec<(Place, State)> {
    let places = setting.operations.iter().filter_map(|operation| {
        let place = operation.place()?;
        let Ok(Reading::Found(now)) = system.read(&place) else {
            return None;
        };
        let goal = operation.goal(&now)?;
        (!goal.is_empty()).then(|| (place, now.limited_to(&goal)))
    });
    places.collect()
}

/// Zistí stav jednej voľby.
pub(crate) fn examine<'a>(
    system: &dyn System,
    windows: &Result<Windows, SystemError>,
    setting: &'a Setting,
) -> PlanItem<'a> {
    let mut left_out = Vec::new();
    let status = match windows {
        Err(error) => Status::Unknown(format!("verzia Windows je neznáma: {error}")),
        Ok(windows) => match unsuitable(windows, setting) {
            Some(reason) => Status::NotApplicable(reason),
            None => compare(system, setting, &mut left_out),
        },
    };
    PlanItem {
        setting,
        status,
        left_out,
    }
}

fn unsuitable(windows: &Windows, setting: &Setting) -> Option<NotApplicable> {
    if windows
        .edition
        .is_none_or(|edition| !setting.editions.contains(&edition))
    {
        return Some(NotApplicable::Edition(windows.edition));
    }
    (windows.build < setting.min_build).then_some(NotApplicable::Build {
        current: windows.build,
        required: setting.min_build,
    })
}

/// Porovná dnešný stav s cieľom. Ak sa čo i len jedna časť nedá zistiť, nezmení sa žiadna:
/// napoly nastavená voľba je horšia než nenastavená.
fn compare(system: &dyn System, setting: &Setting, left_out: &mut Vec<String>) -> Status {
    let mut changes = Vec::new();
    let mut ready = None;
    let mut concerned = false;
    // Dnešný názov sa overí aj bez textu, iná prázdna voľba nemá čo zisťovať.
    let is_name = (setting.field()).is_some_and(|field| !field.name.is_in_browsers());
    if setting.is_blank() && !is_name {
        return Status::AlreadySet;
    }
    let taken = setting.taken(system);
    for (index, operation) in setting.operations.iter().enumerate() {
        if let Some(Some(reason)) = taken.get(index) {
            if !left_out.contains(reason) {
                left_out.push(reason.clone());
            }
            continue;
        }
        // Jediné miesto, kde sa o zákaze rozhoduje; plán aj vykonanie idú cezeň v oboch častiach.
        let guard = match operation {
            Operation::Startup(StartupOperation { guard, .. }) => *guard,
            _ => None,
        };
        if let Some(reason) = guard {
            left_out.push(reason.to_owned());
            continue;
        }
        let Some(place) = operation.place() else {
            return Status::Unknown("ZORA tento úkon ešte nevie vykonať".to_owned());
        };
        if let Some(reason) = system.obstacle(&place) {
            left_out.push(reason);
            continue;
        }
        let now = match system.read(&place) {
            Ok(Reading::Found(state)) => state,
            Ok(Reading::Absent(reason)) => {
                left_out.push(reason);
                continue;
            }
            Err(error) => return Status::Unknown(error.to_string()),
        };
        let Some(applied) = operation.goal(&now) else {
            return Status::Unknown(SystemError::UnexpectedType.to_string());
        };
        if applied.is_empty() {
            left_out.push("počítač nemá batériu, pre ktorú je nastavenie určené".to_owned());
            continue;
        }
        concerned = true;
        let original = now.limited_to(&applied);
        if original != applied {
            changes.push(Change {
                place,
                original,
                applied,
            });
        } else if place == Place::RestorePoint {
            ready = system.remark(&place);
        }
    }
    if !changes.is_empty() {
        Status::Change(changes)
    } else if !concerned {
        // Nezostalo nič, čoho by sa voľba mohla týkať.
        let reason = left_out.join("; ");
        left_out.clear();
        Status::NotApplicable(NotApplicable::Absent(reason))
    } else {
        left_out.extend(ready);
        Status::AlreadySet
    }
}
