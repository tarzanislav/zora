//! Rozdiel dvoch snímok a odkiaľ zmena pochádza. Pôvodca sa nedá zistiť, iba odvodiť: z miesta, z času
//! a zo záznamu, ktorý si ZORA robí pred každou zmenou.

use zora_core::record::Record;
use zora_core::state::State;

use crate::snapshot::{Area, Fact, Snapshot, locate};

/// Kto zmenu asi urobil.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// ZORA ju má v zázname a je tam to, čo zapísala.
    Zora(String),
    /// ZORA ju vrátila: jej záznam zmizol a je tam pôvodný stav.
    Returned(String),
    /// Stala sa, kým bežal inštalátor, ktorý spustila ZORA.
    Installer,
    /// Nič z toho. Miesto môže patriť týmto voľbám, ale hodnotu nezapísala ZORA.
    Outside(Vec<String>),
}

impl Mark {
    /// Do riadka.
    pub fn text(&self) -> String {
        match self {
            Self::Zora(choice) => format!("ZORA {choice}"),
            Self::Returned(choice) => format!("ZORA vrátila {choice}"),
            Self::Installer => "inštalátor spustený ZOROU".to_owned(),
            Self::Outside(choices) if choices.is_empty() => "mimo ZORY".to_owned(),
            Self::Outside(choices) => format!("mimo ZORY, miesto voľby {}", choices.join(", ")),
        }
    }
}

/// Zmena, ktorú má ZORA vo svojich záznamoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    /// Označenie voľby, programu alebo aplikácie.
    pub choice: String,
    /// Kde v snímke to je; `None`, keď to Dohľad nečíta.
    pub place: Option<(Area, String)>,
    /// Čo tam má byť po zmene a čo tam bolo pred ňou.
    pub after: Goal,
    /// Pôvodný stav.
    pub before: Goal,
}

/// Čo má platiť o položke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// Presne tento stav.
    State(State),
    /// Položka má byť v zozname.
    Present,
    /// Položka v zozname byť nemá.
    Gone,
}

impl Goal {
    /// Či o dnešnej položke platí. Porovnáva sa iba to, čo zmena naozaj mení.
    fn holds(&self, now: Option<&Fact>) -> bool {
        match self {
            Self::State(goal) => {
                let now = now.and_then(|fact| fact.state.clone());
                now.is_some_and(|now| now.limited_to(goal) == *goal)
            }
            Self::Present => now.is_some(),
            Self::Gone => now.is_none(),
        }
    }
}

/// Pri sieťovom disku sa pozná iba to, či je.
fn goal(state: State) -> Goal {
    match state {
        State::NetworkDrive(None) => Goal::Gone,
        State::NetworkDrive(Some(_)) => Goal::Present,
        state => Goal::State(state),
    }
}

/// Zmeny zo záznamu na vrátenie.
pub fn own(record: Record) -> Vec<Own> {
    let entries = record.entries.into_iter();
    let changes = entries.flat_map(|entry| {
        let changes = entry.changes.into_iter();
        changes.map(move |change| Own {
            choice: entry.setting.clone(),
            place: locate(&change.place),
            after: goal(change.applied),
            before: goal(change.original),
        })
    });
    changes.collect()
}

/// Jedna zmena medzi snímkami.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Oblasť.
    pub area: Area,
    /// Kľúč v nej.
    pub key: String,
    /// Čo sa zmenilo.
    pub label: String,
    /// Z čoho.
    pub from: String,
    /// Na čo.
    pub to: String,
    /// Kto to asi urobil.
    pub mark: Mark,
}

impl Change {
    /// Riadok: značka, čo, z čoho a na čo.
    pub fn text(&self) -> String {
        let Self {
            label,
            from,
            to,
            mark,
            ..
        } = self;
        format!("[{}] {label}: {from} → {to}", mark.text())
    }
}

/// Čo je o zmenách známe.
pub struct Evidence<'a> {
    /// Záznamy ZORY v čase staršej snímky.
    pub before: &'a [Own],
    /// Záznamy ZORY teraz.
    pub after: &'a [Own],
    /// Či medzi snímkami bežal inštalátor spustený ZOROU.
    pub installer: bool,
    /// Ktorým voľbám katalógu miesto patrí.
    pub choices: &'a dyn Fn(Area, &str) -> Vec<String>,
}

impl Evidence<'_> {
    fn judge(&self, area: Area, key: &str, now: Option<&Fact>) -> Mark {
        let here = |own: &&Own| {
            let place = own.place.as_ref();
            place.is_some_and(|(own, place)| *own == area && place == key)
        };
        // Posledný beh má prednosť, ten istý kľúč mohlo meniť viac behov.
        let done = self
            .after
            .iter()
            .filter(here)
            .rfind(|own| own.after.holds(now));
        if let Some(own) = done {
            return Mark::Zora(own.choice.clone());
        }
        let still = |own: &&Own| self.after.contains(own);
        let mut gone = self.before.iter().filter(here).filter(|own| !still(own));
        if let Some(own) = gone.rfind(|own| own.before.holds(now)) {
            return Mark::Returned(own.choice.clone());
        }
        let choices = (self.choices)(area, key);
        if self.installer && choices.is_empty() {
            Mark::Installer
        } else {
            Mark::Outside(choices)
        }
    }

    /// Čo ZORA odvtedy zapísala do záznamu, ale na počítači to nie je.
    pub fn unseen(&self, now: &Snapshot) -> Vec<Unseen> {
        let new = self.after.iter().filter(|own| !self.before.contains(own));
        let mut found: Vec<Unseen> = new
            .filter_map(|own| {
                let Some((area, key)) = &own.place else {
                    return Some(Unseen {
                        choice: own.choice.clone(),
                        place: None,
                    });
                };
                let facts = now.area(*area)?;
                let fact = facts.get(key);
                (!own.after.holds(fact)).then(|| Unseen {
                    choice: own.choice.clone(),
                    place: Some((
                        fact.map_or_else(|| key.clone(), |fact| fact.label.clone()),
                        fact.map_or_else(|| "nie je".to_owned(), |fact| fact.text.clone()),
                    )),
                })
            })
            .collect();
        found.dedup();
        found
    }
}

/// Zmena, ktorú ZORA ohlásila a Dohľad ju nevidí.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unseen {
    /// Voľba.
    pub choice: String,
    /// Čo sa čakalo inak a čo tam je; `None`, keď to miesto Dohľad nečíta.
    pub place: Option<(String, String)>,
}

/// Rozdiely dvoch snímok. Oblasť, ktorá v niektorej chýba, sa vynechá.
pub fn compare(old: &Snapshot, new: &Snapshot, evidence: &Evidence<'_>) -> Vec<Change> {
    let mut changes = Vec::new();
    for area in Area::ALL {
        let (Some(old), Some(new)) = (old.area(area), new.area(area)) else {
            continue;
        };
        let missing = old.keys().filter(|key| !new.contains_key(*key));
        for key in new.keys().chain(missing) {
            let (from, to) = (old.get(key), new.get(key));
            if from == to {
                continue;
            }
            let word = |fact: Option<&Fact>| {
                fact.map_or_else(|| "nie je".to_owned(), |fact| fact.text.clone())
            };
            let (text_from, mut text_to) = (word(from), word(to));
            if text_from == text_to {
                text_to.push_str(" (iný obsah)");
            }
            let label = to.or(from).map(|fact| fact.label.clone());
            changes.push(Change {
                area,
                key: key.clone(),
                label: label.unwrap_or_default(),
                from: text_from,
                to: text_to,
                mark: evidence.judge(area, key, to),
            });
        }
    }
    changes
}
