//! Rozdelenie volieb medzi okno a skrytú časť a spojenie výsledkov. Beží bez práv správcu. Programy
//! inštaluje vždy skrytá časť, okno jej pošle iba ich obsah.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;
use std::time::Duration;

use zora_core::catalog::{Operation, Scope, Setting};
use zora_core::choice::Choice;
use zora_core::plan::{Status, plan};
use zora_core::record::{ComputerRun, Record};
use zora_core::startup::find;
use zora_core::system::System;

use crate::part::{self, Run};
use crate::programs::{UNINSTALL_MINUTES, send_content};
use crate::protocol::{
    MAX_REPLY, ProgramReport, ProgramResult, Reply, Request, SetReport, SetResult, UndoResult,
    receive, send,
};
use crate::store::{last_number, newest};
use crate::supply::Ready;
use crate::{Folder, Link, Records};

/// Najdlhšie čakanie na ďalšiu správu. Jedna voľba môže zastavovať viac služieb a pri neúspechu
/// ich aj spúšťať späť, na každú sa čaká najviac pol minúty.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// O koľko minút dlhšie môže trvať voľba, pri ktorej pracuje Windows sám.
const SLOW_MINUTES: u32 = 20;

/// Pripraví programy na inštaláciu. Čo sa pripraviť nedalo, ohlási sama.
pub type Supply<'a, 'p> = &'a mut dyn FnMut(&mut dyn FnMut(&Reply)) -> Vec<Ready<'p>>;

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
    /// Programy, s ktorými je hotovo.
    programs: Vec<String>,
    /// Voľba alebo program, ktorý sa začal a ešte neskončil.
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
            Reply::Program(result) => {
                self.started = None;
                self.programs.push(result.program);
            }
            _ => {}
        }
    }

    /// Doplní výsledok programom, o ktorých skrytá časť nepovedala nič.
    fn finish_programs(&mut self, programs: &[String], reason: &str) {
        let started = self.started.take();
        for program in programs {
            if self.programs.contains(program) {
                continue;
            }
            let report = if started.as_ref() == Some(program) {
                ProgramReport::Failed(format!(
                    "{reason}; ako to dopadlo, uvidíš pri ďalšom spustení"
                ))
            } else {
                ProgramReport::Skipped(reason.to_owned())
            };
            let program = program.clone();
            self.note(Reply::Program(ProgramResult { program, report }));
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
    /// Skrytá časť sa spustí najviac raz a iba vtedy, keď na počítači naozaj je čo meniť. Programy
    /// pripraví `supply` ešte pred ňou; ich výsledky dostane iba `progress`.
    pub fn set(
        &mut self,
        settings: &[&Setting],
        supply: Supply<'_, '_>,
        progress: &mut dyn FnMut(&Reply),
    ) -> Vec<SetResult> {
        let mut results = Results {
            done: BTreeMap::new(),
            programs: Vec::new(),
            started: None,
            progress,
        };
        let (mut remote, mut last) = (Vec::new(), Vec::new());
        for item in plan(&*self.system, distinct(settings, Scope::Computer)) {
            match item.status {
                // Čo sa nedá prečítať bez práv správcu, možno prečíta skrytá časť.
                Status::Change(_) | Status::Unknown(_) => remote.push(item.setting),
                Status::AlreadySet if item.setting.follows_programs() => last.push(item),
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
        // Heslo k sieťovému disku nemá čakať, kým sa sťahujú programy a človek odpovie na otázku
        // Windows.
        set_account(&mut *self.system, &mut run, &drives, &mut results);
        self.system.forget_password();
        let mut ready = supply(&mut |reply| results.note(reply.clone()));
        for item in last {
            if ready.is_empty() {
                results.add(item.setting, SetReport::AlreadySet, item.left_out);
            } else {
                // Program, ktorý teraz pribudne, ju ešte nemá.
                remote.push(item.setting);
            }
        }
        if ready.is_empty() && remote.iter().all(|setting| setting.is_restore_point()) {
            for point in remote.drain(..) {
                results.note(part::needless(point));
            }
        }
        if !remote.is_empty() || !ready.is_empty() {
            let (helper, catalog) = (&mut self.helper, self.catalog);
            let same = set_computer(helper, catalog, &remote, &mut ready, &mut results);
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

    /// Odinštaluje programy, ktoré pridala ZORA. Výsledok každého dostane `progress`.
    pub fn uninstall(&mut self, ids: &[String], progress: &mut dyn FnMut(&Reply)) {
        let mut results = Results {
            done: BTreeMap::new(),
            programs: Vec::new(),
            started: None,
            progress,
        };
        let request = Request::Uninstall(ids.to_vec());
        let done = remote(&mut self.helper, &[], &request, &mut [], &mut |reply| {
            if is_about(&reply, ids) {
                results.note(reply);
            }
        });
        results.finish_programs(ids, &done.err().unwrap_or_else(silence));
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
            let done = remote(&mut self.helper, self.catalog, &request, &mut [], &mut note);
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
            let _ = run.set(system, Scope::Account, settings, false, &mut sink);
        }
        Err(reason) => {
            for setting in settings {
                results.add(setting, SetReport::Skipped(reason.clone()), Vec::new());
            }
        }
    }
}

/// Prečo výsledok chýba, keď skrytá časť skončila bez chyby.
fn silence() -> String {
    "skrytá časť o tom nepodala správu".to_owned()
}

/// Či správa o programe patrí niektorému z tých, ktoré okno poslalo.
fn is_about(reply: &Reply, programs: &[String]) -> bool {
    match reply {
        Reply::Started(id) => programs.contains(id),
        Reply::Program(result) => programs.contains(&result.program),
        Reply::Confirming => true,
        _ => false,
    }
}

/// Nastaví voľby počítača a nainštaluje pripravené programy cez skrytú časť. Výsledok dostane
/// všetko, aj keď skrytá časť zlyhá. Vráti číslo, pod ktorým skrytá časť beh zapísala.
fn set_computer(
    helper: &mut Start<'_>,
    catalog: &[Setting],
    settings: &[&Setting],
    ready: &mut [Ready<'_>],
    results: &mut Results<'_>,
) -> Option<u64> {
    let mut record = None;
    let programs: Vec<String> = ready.iter().map(|r| r.program.id.clone()).collect();
    let wanted = programs.iter().map(|id| Choice {
        id: id.clone(),
        text: None,
    });
    let choices = settings.iter().map(|setting| setting.choice());
    let request = Request::Set(choices.chain(wanted).collect());
    let done = remote(helper, catalog, &request, ready, &mut |reply| {
        let own = match &reply {
            Reply::Started(id) => settings.iter().any(|setting| setting.id == *id),
            Reply::Set(result) => settings.iter().any(|s| s.id == result.setting),
            Reply::Record(number) => {
                record = Some(*number);
                false
            }
            _ => false,
        };
        if own || is_about(&reply, &programs) {
            results.note(reply);
        }
    });
    let reason = done.err().unwrap_or_else(silence);
    let started = results.started.clone();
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
    results.started = started;
    results.finish_programs(&programs, &reason);
    record
}

/// Bod obnovenia a súčasti Windows robí Windows sám a na pomalom disku mu to trvá dlho.
fn is_slow(setting: &Setting) -> bool {
    let mut operations = setting.operations.iter();
    operations.any(|operation| matches!(operation, Operation::Special(_)))
}

/// Spustí skrytú časť, pošle jej žiadosť a odovzdáva jej správy, kým neskončí. Obsah programu jej
/// pošle, iba keď si ho vypýta, a každý najviac raz. V `catalog` sa hľadajú voľby, ktoré trvajú dlhšie.
fn remote(
    helper: &mut Start<'_>,
    catalog: &[Setting],
    request: &Request,
    ready: &mut [Ready<'_>],
    sink: &mut dyn FnMut(Reply),
) -> Result<(), String> {
    let broken = |error| format!("spojenie so skrytou časťou s právami správcu zlyhalo: {error}");
    let unexpected = || "skrytá časť poslala nečakanú správu".to_owned();
    let mut link = helper()?;
    let mut started = false;
    let minutes = |minutes: u32| Duration::from_secs(u64::from(minutes) * 60) + PATIENCE;
    let installs: Vec<(String, Duration)> = (ready.iter())
        .map(|ready| (ready.program.id.clone(), minutes(ready.program.minutes)))
        .collect();
    let mut left: Vec<&mut Ready<'_>> = ready.iter_mut().collect();
    // Odinštalovanie sa neohlási dopredu, preto sa naň čaká dlhšie od začiatku.
    let usual = match request {
        Request::Uninstall(_) => minutes(UNINSTALL_MINUTES),
        _ => PATIENCE,
    };
    let mut patience = usual;
    loop {
        let reply = receive(&mut *link, patience, MAX_REPLY).map_err(broken)?;
        patience = usual;
        match reply {
            Reply::Ready if !started => {
                started = true;
                send(&mut *link, PATIENCE, request).map_err(broken)?;
            }
            Reply::Refused(reason) => return Err(reason),
            Reply::Finished if started => return Ok(()),
            Reply::Content(id) if started => {
                let wanted = left.iter().position(|ready| ready.program.id == id);
                let ready = left.remove(wanted.ok_or_else(unexpected)?);
                send_content(&mut *link, ready.program, &mut ready.content).map_err(broken)?;
                patience = minutes(ready.program.minutes);
            }
            Reply::Started(id) if started => {
                if find(catalog, &id).is_some_and(|setting| is_slow(&setting)) {
                    patience = minutes(SLOW_MINUTES);
                }
                // Obsah programu bez pevného odtlačku je v skrytej časti už pred otázkou.
                if let Some((_, long)) = installs.iter().find(|(program, _)| *program == id) {
                    patience = *long;
                }
                sink(Reply::Started(id));
            }
            reply if started => sink(reply),
            _ => return Err(unexpected()),
        }
    }
}
