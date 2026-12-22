//! Rozdelenie volieb medzi okno a skrytú časť a spojenie výsledkov. Beží bez práv správcu.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::plan::{Status, plan};
use zora_core::record::{ComputerRun, Record};
use zora_core::system::System;

use crate::part::{self, Run};
use crate::protocol::{MAX_REPLY, Reply, Request, SetReport, SetResult, UndoResult, receive, send};
use crate::store::{last_number, newest};
use crate::{Folder, Link, Records};

/// Najdlhšie čakanie na ďalšiu správu. Jedna voľba môže zastavovať viac služieb a pri neúspechu
/// ich aj spúšťať späť, na každú sa čaká najviac pol minúty.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// Spustí skrytú časť a vráti spojenie s ňou, alebo dôvod, prečo to nešlo.
type Start<'a> = Box<dyn FnMut() -> Result<Box<dyn Link>, String> + 'a>;

/// Jeden beh ZORY, spoločný pre okno aj textový režim.
pub struct Session<'a> {
    /// Katalóg nastavení.
    pub catalog: &'a [Setting],
    /// Tento počítač.
    pub system: Box<dyn System + 'a>,
    /// Záznamy konta, alebo dôvod, prečo sa voľby konta vynechajú.
    pub account: Result<Folder, String>,
    /// Záznamy počítača. Okno ich iba číta.
    pub computer: Box<dyn Records + 'a>,
    /// Spustenie skrytej časti.
    pub helper: Start<'a>,
}

/// Čo by sa teraz vrátilo.
#[derive(Debug, Default)]
pub struct Last {
    /// Číslo a záznam posledného behu konta.
    account: Option<(u64, Record)>,
    /// Číslo a záznam zmien počítača z toho istého behu.
    computer: Option<(u64, Record)>,
    /// Prečo sa niektorý záznam nedá použiť.
    pub problems: Vec<String>,
}

impl Last {
    /// Záznamy v poradí, v akom sa budú vracať.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        let runs = self.computer.iter().chain(&self.account);
        runs.map(|(_, record)| record)
    }

    /// Kedy sa beh začal, v milisekundách od roku 1970. `None`, keď niet čo vrátiť.
    pub fn time(&self) -> Option<u64> {
        let runs = self.computer.iter().chain(&self.account);
        runs.map(|(number, _)| *number).next()
    }

    /// Či treba na vrátenie práva správcu.
    pub fn needs_rights(&self) -> bool {
        self.computer.is_some()
    }
}

/// Ako dopadlo vrátenie.
#[derive(Debug, Default)]
pub struct Undone {
    /// Výsledok pre každé miesto zo záznamov.
    pub results: Vec<UndoResult>,
    /// Prečo sa niektorá časť nevrátila vôbec alebo celá.
    pub problems: Vec<String>,
}

/// Výsledky, ktoré postupne prichádzajú z oboch častí.
struct Results<'a> {
    done: BTreeMap<String, SetResult>,
    /// Voľba, ktorá sa začala a ešte neskončila.
    started: Option<String>,
    progress: &'a mut dyn FnMut(&Reply),
}

impl Results<'_> {
    fn note(&mut self, reply: Reply) {
        (self.progress)(&reply);
        match reply {
            Reply::Started(id) => self.started = Some(id),
            Reply::Set(result) => {
                self.started = None;
                self.done.insert(result.setting.clone(), result);
            }
            _ => {}
        }
    }

    fn add(&mut self, setting: &Setting, report: SetReport, left_out: Vec<String>) {
        let setting = setting.id.clone();
        self.note(Reply::Set(SetResult {
            setting,
            report,
            left_out,
        }));
    }
}

impl Session<'_> {
    /// Nastaví vybrané voľby a vráti výsledky v ich poradí.
    ///
    /// Skrytá časť sa spustí najviac raz a iba vtedy, keď na počítači naozaj je čo meniť.
    pub fn set(
        &mut self,
        settings: &[&Setting],
        progress: &mut dyn FnMut(&Reply),
    ) -> Vec<SetResult> {
        let mut results = Results {
            done: BTreeMap::new(),
            started: None,
            progress,
        };
        let mut remote = Vec::new();
        for item in plan(&*self.system, distinct(settings, Scope::Computer)) {
            match item.status {
                // Čo sa nedá prečítať bez práv správcu, možno prečíta skrytá časť.
                Status::Change(_) | Status::Unknown(_) => remote.push(item.setting),
                Status::AlreadySet => {
                    results.add(item.setting, SetReport::AlreadySet, item.left_out);
                }
                Status::NotApplicable(reason) => {
                    let report = SetReport::NotApplicable(reason.to_string());
                    results.add(item.setting, report, item.left_out);
                }
            }
        }
        let own = distinct(settings, Scope::Account).into_iter();
        let (drives, others): (Vec<_>, Vec<_>) = own.partition(|s| s.drive_example().is_some());
        let account = self.account.as_ref().map_err(Clone::clone);
        let mut run = account.map(|records| Run::new(records));
        if let Ok(run) = &mut run {
            run.relate(relation(&*self.computer, None));
        }
        // Heslo k sieťovému disku nemá čakať, kým človek odpovie na otázku Windows.
        set_account(&mut *self.system, &mut run, &drives, &mut results);
        self.system.forget_password();
        if !remote.is_empty() {
            let same = set_computer(&mut self.helper, &remote, &mut results);
            if let Ok(run) = &mut run {
                run.relate(relation(&*self.computer, same));
            }
        }
        set_account(&mut *self.system, &mut run, &others, &mut results);
        settings
            .iter()
            .filter_map(|setting| results.done.get(&setting.id).cloned())
            .collect()
    }

    /// Nájde posledný beh, ktorý sa dá vrátiť. Iba číta.
    pub fn last(&self) -> Last {
        let mut last = Last::default();
        let mut find = |records: Result<&dyn Records, String>| {
            records.and_then(newest).unwrap_or_else(|reason| {
                last.problems.push(reason);
                None
            })
        };
        let account = self.account.as_ref().map(|records| records as &dyn Records);
        let account = find(account.map_err(Clone::clone));
        let computer = find(Ok(&*self.computer));
        // Ako je na tom posledný záznam počítača voči poslednému behu konta. Skorší príde na rad
        // nabudúce.
        let both = account.as_ref().zip(computer.as_ref());
        let order = both.map(|((_, record), (number, _))| match record.computer {
            Some(ComputerRun::Same(same)) => number.cmp(&same),
            Some(ComputerRun::Earlier(earlier)) if *number <= earlier => Ordering::Less,
            _ => Ordering::Greater,
        });
        last.account = account.filter(|_| order != Some(Ordering::Greater));
        last.computer = computer.filter(|_| order != Some(Ordering::Less));
        last
    }

    /// Čo by vrátenie tohto behu urobilo, v poradí katalógu od konca. Iba číta.
    pub fn preview_undo(&self, last: &Last) -> Vec<UndoResult> {
        let look = |scope, run: &Option<(u64, Record)>| {
            run.iter()
                .flat_map(|(_, record)| {
                    part::preview_undo(&*self.system, scope, self.catalog, record)
                })
                .collect::<Vec<_>>()
        };
        let mut results = look(Scope::Computer, &last.computer);
        results.extend(look(Scope::Account, &last.account));
        self.sort_undone(&mut results);
        results
    }

    fn sort_undone(&self, results: &mut [UndoResult]) {
        let position = |id: &str| self.catalog.iter().position(|setting| setting.id == id);
        results.sort_by_key(|result| Reverse(position(&result.setting)));
    }

    /// Vráti zmeny posledného behu, od poslednej po prvú. Čo sa nepodarí, ostáva v zázname a zakrýva
    /// skoršie behy, kým to človek neuzavrie: s `close` sa záznam po pokuse zmaže aj tak.
    pub fn undo(&mut self, close: bool, progress: &mut dyn FnMut(&Reply)) -> Undone {
        let last = self.last();
        let mut undone = Undone {
            results: Vec::new(),
            problems: last.problems,
        };
        let mut note = |reply: Reply| {
            progress(&reply);
            if let Reply::Undone(result) = reply {
                undone.results.push(result);
            }
        };
        if let Some((record, _)) = last.computer {
            let request = Request::Undo { record, close };
            let done = remote(&mut self.helper, &request, &mut note);
            undone.problems.extend(done.err());
        }
        if let (Some(run), Ok(records)) = (&last.account, &self.account) {
            let (system, catalog) = (&mut *self.system, self.catalog);
            let done = part::undo(
                system,
                Scope::Account,
                catalog,
                records,
                run,
                close,
                &mut note,
            );
            undone.problems.extend(done.err());
        }
        self.sort_undone(&mut undone.results);
        undone
    }
}

/// Voľby jednej časti programu, každá iba raz.
fn distinct<'a>(settings: &[&'a Setting], scope: Scope) -> Vec<&'a Setting> {
    let mut chosen: Vec<&Setting> = Vec::new();
    for setting in settings.iter().filter(|setting| setting.scope == scope) {
        if chosen.iter().all(|other| other.id != setting.id) {
            chosen.push(setting);
        }
    }
    chosen
}

/// Posledný záznam počítača voči behu konta; `same` je číslo, pod ktorým sa zapísal ten istý beh.
fn relation(computer: &dyn Records, same: Option<u64>) -> Option<ComputerRun> {
    let last = last_number(computer).ok().flatten()?;
    Some(if same == Some(last) {
        ComputerRun::Same(last)
    } else {
        ComputerRun::Earlier(last)
    })
}

/// Nastaví voľby konta, alebo pri každej povie, prečo sa to nedá.
fn set_account(
    system: &mut dyn System,
    run: &mut Result<Run<'_>, String>,
    settings: &[&Setting],
    results: &mut Results<'_>,
) {
    match run {
        Ok(run) => {
            let mut sink = |reply| {
                results.note(reply);
                Ok(())
            };
            // Vlastné výsledky sa doručia vždy, takže chyba tu nastať nemôže.
            let _ = run.set(system, Scope::Account, settings, &mut sink);
        }
        Err(reason) => {
            for setting in settings {
                results.add(setting, SetReport::Skipped(reason.clone()), Vec::new());
            }
        }
    }
}

/// Nastaví voľby počítača cez skrytú časť. Výsledok dostane každá, aj keď skrytá časť zlyhá. Vráti
/// číslo, pod ktorým skrytá časť beh zapísala.
fn set_computer(
    helper: &mut Start<'_>,
    settings: &[&Setting],
    results: &mut Results<'_>,
) -> Option<u64> {
    let mut record = None;
    let choices = settings.iter().map(|setting| setting.choice()).collect();
    let done = remote(helper, &Request::Set(choices), &mut |reply| {
        let id = match &reply {
            Reply::Started(id) => id,
            Reply::Set(result) => &result.setting,
            Reply::Record(number) => {
                record = Some(*number);
                return;
            }
            _ => return,
        };
        if settings.iter().any(|setting| setting.id == *id) {
            results.note(reply);
        }
    });
    let reason = done.err();
    let reason = reason.unwrap_or_else(|| "skrytá časť o voľbe nepodala správu".to_owned());
    let started = results.started.take();
    for setting in settings {
        if results.done.contains_key(&setting.id) {
            continue;
        }
        let report = if started.as_ref() == Some(&setting.id) {
            // Záznam sa ukladá pred zmenou, takže ak sa niečo zmenilo, dá sa to vrátiť.
            SetReport::Failed {
                reason: format!("{reason}; voľba mohla ostať zmenená"),
                restored: false,
            }
        } else {
            SetReport::Skipped(reason.clone())
        };
        results.add(setting, report, Vec::new());
    }
    record
}

/// Spustí skrytú časť, pošle jej žiadosť a odovzdáva jej správy, kým neskončí.
fn remote(
    helper: &mut Start<'_>,
    request: &Request,
    sink: &mut dyn FnMut(Reply),
) -> Result<(), String> {
    let broken = |error| format!("spojenie so skrytou časťou s právami správcu zlyhalo: {error}");
    let mut link = helper()?;
    let mut ready = false;
    loop {
        match receive(&mut *link, PATIENCE, MAX_REPLY).map_err(broken)? {
            Reply::Ready if !ready => {
                ready = true;
                send(&mut *link, PATIENCE, request).map_err(broken)?;
            }
            Reply::Refused(reason) => return Err(reason),
            Reply::Finished if ready => return Ok(()),
            reply if ready => sink(reply),
            _ => return Err("skrytá časť poslala nečakanú správu".to_owned()),
        }
    }
}
