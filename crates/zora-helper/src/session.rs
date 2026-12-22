//! Rozdelenie volieb medzi okno a skrytú časť a spojenie výsledkov. Beží bez práv správcu.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::plan::{Status, plan};
use zora_core::record::Record;
use zora_core::system::System;

use crate::part::{self, Target};
use crate::protocol::{MAX_REPLY, Reply, Request, SetReport, SetResult, UndoResult, receive, send};
use crate::store::newest;
use crate::{Folder, Link, Records, begin};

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
        let runs = self.account.iter().chain(&self.computer);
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
        let own = distinct(settings, Scope::Account);
        let target: Target<'_> = match &self.account {
            // Beh konta sa začne vždy, aj keď sa mení iba počítač: podľa neho sa pri vrátení pozná,
            // že novší záznam počítača patrí k tomuto behu.
            Ok(records) => {
                let after = newest(&*self.computer).unwrap_or_default();
                begin(records, after).map(|number| (records as &dyn Records, number))
            }
            Err(reason) => Err(reason.clone()),
        };
        let mut record = Record::default();
        if !remote.is_empty() {
            set_computer(&mut self.helper, &remote, &mut results);
        }
        let computer_changed = remote.iter().any(|setting| {
            results.done.get(&setting.id).is_some_and(|result| {
                matches!(
                    result.report,
                    SetReport::Changed(_)
                        | SetReport::Failed {
                            restored: false,
                            ..
                        }
                )
            })
        });
        match &self.account {
            Ok(_) => {
                let mut sink = |reply| {
                    results.note(reply);
                    Ok(())
                };
                // Vlastné výsledky sa doručia vždy, takže chyba tu nastať nemôže.
                let _ = part::set(
                    &mut *self.system,
                    Scope::Account,
                    &own,
                    &target,
                    &mut record,
                    &mut sink,
                );
            }
            Err(reason) => {
                for setting in own {
                    results.add(setting, SetReport::Skipped(reason.clone()), Vec::new());
                }
            }
        }
        if let (true, false, Ok((records, number))) =
            (record.entries.is_empty(), computer_changed, &target)
        {
            // Nič sa nezmenilo, prázdny beh by pri vrátení iba zavadzal.
            let _ = records.remove(*number);
        }
        settings
            .iter()
            .filter_map(|setting| results.done.get(&setting.id).cloned())
            .collect()
    }

    /// Nájde posledný beh, ktorý sa dá vrátiť. Iba číta.
    pub fn last(&self) -> Last {
        self.find_last().0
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

    /// Ako [`Session::last`], a k tomu, či záznamy počítača vôbec možno čítať.
    fn find_last(&self) -> (Last, bool) {
        let load = |records: &dyn Records| match newest(records)? {
            Some(number) => Ok(Some((number, records.load(number)?))),
            None => Ok(None),
        };
        let mut last = Last::default();
        let computer = load(&*self.computer);
        let account = self.account.as_ref().map_err(Clone::clone);
        match account.and_then(|records| last_account(records, &computer)) {
            Ok(found) => last.account = found,
            Err(reason) => last.problems.push(reason),
        }
        match computer {
            Ok(found) => {
                // Starší záznam počítača patrí k skoršiemu behu, príde naň rad nabudúce.
                let start = last.account.as_ref().map_or(0, |(number, _)| *number);
                last.computer = found.filter(|(number, _)| *number >= start);
                (last, true)
            }
            Err(reason) => {
                last.problems.push(reason);
                (last, false)
            }
        }
    }

    /// Vráti zmeny posledného behu, od poslednej po prvú.
    pub fn undo(&mut self, progress: &mut dyn FnMut(&Reply)) -> Undone {
        let (last, mut settled) = self.find_last();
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
        if last.computer.is_some() {
            let done = remote(&mut self.helper, &Request::Undo, &mut |reply| {
                if let Reply::Undone(result) = &reply {
                    settled &= result.report.is_settled();
                }
                note(reply);
            });
            if let Err(reason) = done {
                settled = false;
                undone.problems.push(reason);
            }
        }
        if let (Some((number, record)), Ok(records)) = (&last.account, &self.account) {
            let (scope, catalog) = (Scope::Account, self.catalog);
            settled &= part::undo(&mut *self.system, scope, catalog, record, &mut note);
            // Kým nie je hotová aj časť pre počítač, ostáva záznam oboch: nabudúce sa podľa neho
            // nájde ten istý beh a čo už je vrátené, to sa iba potvrdí.
            if settled && let Err(reason) = records.remove(*number) {
                undone.problems.push(reason);
            }
        }
        self.sort_undone(&mut undone.results);
        undone
    }
}

/// Posledný beh konta. Prázdny záznam, ktorý ostal po násilne ukončenom programe, sa preskočí, aby
/// nezakryl skoršie zmeny; neprázdny záznam počítača z toho istého behu však znamená, že beh platí.
fn last_account(
    records: &Folder,
    computer: &Result<Option<(u64, Record)>, String>,
) -> Result<Option<(u64, Record)>, String> {
    let belongs = |number| match computer {
        Ok(Some((other, record))) => *other >= number && !record.entries.is_empty(),
        Ok(None) => false,
        Err(_) => true,
    };
    let mut numbers = records.numbers()?;
    numbers.sort_unstable_by(|a, b| b.cmp(a));
    for number in numbers {
        let record = records.load(number)?;
        if !record.entries.is_empty() || belongs(number) {
            return Ok(Some((number, record)));
        }
    }
    Ok(None)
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

/// Nastaví voľby počítača cez skrytú časť. Výsledok dostane každá, aj keď skrytá časť zlyhá.
fn set_computer(helper: &mut Start<'_>, settings: &[&Setting], results: &mut Results<'_>) {
    let choices = settings.iter().map(|setting| setting.choice()).collect();
    let done = remote(helper, &Request::Set(choices), &mut |reply| {
        let id = match &reply {
            Reply::Started(id) => id,
            Reply::Set(result) => &result.setting,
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
