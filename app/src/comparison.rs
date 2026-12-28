//! Pred a po v okne, v zázname aj v správe: kedy sa stav počítača zmeria a kde sa výsledok drží. Čo
//! čísla znamenajú, rozhoduje [`zora_core::comparison`].

use std::path::Path;

use serde::Serialize;
use zora_core::apps::App;
use zora_core::comparison::{Moment, Row, Snapshot, Stored, TITLE};
use zora_core::computer::Computer;

use crate::diary;
use crate::run::{Host, lock};

/// Ako sa stav zmeria.
#[derive(Debug, Clone, Copy)]
pub struct Meter {
    /// Táto chvíľa.
    pub now: fn() -> Moment,
    /// Stav počítača; čo je v čerstvom prehľade, sa druhýkrát nezisťuje.
    pub measure: fn(Option<&Computer>) -> Snapshot,
}

/// Porovnanie pre človeka.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    /// Kedy sa meralo.
    when: String,
    rows: Vec<Row>,
    notes: Vec<&'static str>,
    /// To isté voči stavu pred skorším behom.
    earlier: Option<(String, Vec<Row>)>,
    /// Čo oznámiť, keď výsledok práve pribudol.
    pub news: Option<&'static str>,
}

impl View {
    fn new(stored: &Stored, local: impl Fn(u64) -> Option<[u16; 6]>) -> Option<Self> {
        let last = &stored.last;
        let after = last.after?;
        let time = |moment: Moment| match local(moment.time) {
            Some([year, month, day, hour, minute, _]) => {
                format!("{day}. {month}. {year} {hour}:{minute:02}")
            }
            None => "neznámy čas".to_owned(),
        };
        let state = if last.is_after_restart() {
            ", po reštarte"
        } else {
            ""
        };
        let when = |before: &Snapshot| {
            let (before, after) = (time(before.at), time(after.at));
            format!("Pred: {before}. Po: {after}{state}.")
        };
        let earlier = stored.earlier.as_ref();
        Some(Self {
            when: when(&last.before),
            rows: last.rows(),
            notes: last.notes(),
            earlier: earlier.map(|before| (when(before), last.rows_since(before))),
            news: None,
        })
    }

    /// Riadky do záznamu a správy, s dôvodmi a poznámkami.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("{TITLE}. {}", self.when)];
        for row in &self.rows {
            lines.push(format!("{}. {}", row.line(), row.meaning));
        }
        lines.extend(self.notes.iter().map(|note| (*note).to_owned()));
        if let Some((when, rows)) = &self.earlier {
            lines.push(format!("Od skoršieho behu. {when}"));
            lines.extend(rows.iter().map(Row::line));
        }
        lines
    }

    /// Iba čísla, pre krátky výsledok behu bez otázok.
    pub fn short(&self) -> impl Iterator<Item = String> {
        self.rows
            .iter()
            .map(|row| format!("{TITLE} – {}", row.line()))
    }
}

/// Zmeria stav. Aplikácie, ktorých konto je iné než prihlásené, sa nerátajú.
fn measure(host: &Host<'_>, known: Option<&Computer>) -> Snapshot {
    let cleanup = &host.cleanup;
    let has = |app: &App| {
        cleanup
            .packages
            .find(&app.family)
            .map(|found| found.is_some())
    };
    let own: Result<Vec<bool>, String> = cleanup.apps.iter().map(has).collect();
    let own = own
        .ok()
        .filter(|_| cleanup.problem.is_none() && host.data.is_some());
    Snapshot {
        apps: own.map(|own| own.into_iter().filter(|has| *has).count() as u32),
        ..(host.meter.measure)(known)
    }
}

/// Porovnanie jedného behu. Zapíše sa tesne pred prvou zmenou, aby stav pred ňou prežil aj výpadok.
pub struct Tracker {
    previous: Option<Stored>,
    next: Option<Stored>,
    written: bool,
}

impl Tracker {
    /// Pred behom, ktorý nastavuje. `known` je prehľad, ktorým sa začal záznam. Meria sa ešte pred
    /// sťahovaním programov, ich zmazané súbory by inak vyzerali ako uvoľnené miesto.
    pub fn set(host: &Host<'_>, known: Option<&Computer>) -> Self {
        let previous = host.data.as_deref().and_then(Stored::read);
        let before = measure(host, known);
        Self {
            next: Some(Stored::begin(before, previous.as_ref())),
            previous,
            written: false,
        }
    }

    /// Pred behom, ktorý niečo vracia: porovnanie ostane, zmení sa iba stav po ňom.
    pub fn undo(host: &Host<'_>) -> Self {
        let previous = host.data.as_deref().and_then(Stored::read);
        let mut next = previous;
        if let Some(next) = &mut next {
            next.last.undo();
        }
        Self {
            previous,
            next,
            written: false,
        }
    }

    /// Teraz sa ide niečo meniť.
    pub fn change(&mut self, host: &Host<'_>) {
        if !self.written {
            diary::settle();
            if self.next.is_some() {
                save(host.data.as_deref(), self.next.as_ref());
            }
        }
        self.written = true;
    }

    /// Po behu. Keď sa nič nezmenilo, ostane predošlé porovnanie. `programs` je, koľko programov beh
    /// pridal; pri vracaní nič.
    pub fn finish(self, host: &Host<'_>, changed: bool, programs: Option<usize>) -> Option<View> {
        let mut next = self.next?;
        if !changed {
            if self.written {
                save(host.data.as_deref(), self.previous.as_ref());
            }
            return None;
        }
        if let Some(programs) = programs {
            next.last.programs = programs as u32;
        }
        next.last.finish(measure(host, None));
        save(host.data.as_deref(), Some(&next));
        View::new(&next, local)
    }
}

/// Keď sa zapísať nedá, ZORA o porovnaní iba nebude vedieť; na behu to nič nemení.
fn save(data: Option<&Path>, stored: Option<&Stored>) {
    if let Some(data) = data
        && let Err(error) = Stored::write(data, stored)
    {
        diary::trouble("porovnania pred a po", &error);
    }
}

fn local(time: u64) -> Option<[u16; 6]> {
    crate::program::local_time(Some(time))
}

/// Posledné porovnanie. Iba prečíta súbor.
pub fn last(host: &Host<'_>) -> Option<View> {
    View::new(&Stored::read(host.data.as_deref()?)?, local)
}

/// Posledné porovnanie. Po reštarte alebo po prerušenom behu najprv zmeria dnešný stav.
pub fn look(host: &Host<'_>) -> Option<View> {
    let data = host.data.as_deref()?;
    let old = Stored::read(data)?;
    if !old.last.is_due((host.meter.now)()) {
        return View::new(&old, local);
    }
    let mut new = old;
    new.last.remeasure(measure(host, None));
    // Kým pracuje iné okno, patrí súbor jemu.
    let lock = lock(host);
    if lock.is_err() || Stored::read(data) != Some(old) {
        return View::new(&old, local);
    }
    save(Some(data), Some(&new));
    drop(lock);
    let news = if new.last.is_after_restart() {
        "Počítač sa po nastavení reštartoval. Môžeš si pozrieť, čo sa zmenilo."
    } else {
        "Minulá práca sa nedokončila. Môžeš si pozrieť, čo sa zmenilo."
    };
    let first = !old.last.is_after_restart();
    View::new(&new, local).map(|view| View {
        news: first.then_some(news),
        ..view
    })
}
