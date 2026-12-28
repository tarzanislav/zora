//! Samotné sledovanie: začiatok, jedno kolo za sekundu a koniec s porovnaním.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use zora_core::catalog::Setting;
use zora_core::comparison::Moment;

use crate::compare::{Change, Evidence, MISSING, Mark, Own, compare};
use crate::events::{CHANNELS, Channel, Event};
use crate::flood::Flood;
use crate::memory::Memory;
use crate::output::{Output, Weight, lasted, utc};
use crate::processes::{Kind, News, Processes, Running};
use crate::snapshot::{Area, Facts, RUNS, STANDS, Snapshot, choices};
use crate::text::Cleaner;

/// Koľko nových udalostí z jedného denníka sa vezme za jedno kolo a koľko starých pri štarte.
const NEW_EVENTS: usize = 100;
const OLD_EVENTS: usize = 60;
/// Bez pamäti sa staré udalosti čítajú toľkoto dozadu.
const BACK: u64 = 15 * 60_000;
/// Ako často sa zisťuje spotreba a ako často sa najviac zapíše, v milisekundách.
const METER: u64 = 2000;
const METER_LINE: u64 = 10_000;
/// Kolo, ktoré prišlo neskôr, znamená spánok alebo preťažený počítač.
const LATE: u64 = 5000;
/// O koľko sa hodiny musia pohnúť, aby to stálo za riadok.
const CLOCK: u64 = 2000;
/// Snímka pred zmenou sa robí znova, iba keď je tá posledná staršia.
const FRESH: u64 = 10_000;
/// Udalosti o vypnutí, ktoré prídu do tohto času, sú o tom istom.
const SHUTDOWN: u64 = 60_000;
/// Druh riadka poslednej snímky.
const LAST: &str = "koniec";
/// Najviac riadkov jedného zoznamu zmien.
const MAX_CHANGES: usize = 300;
const MB: u64 = 1024 * 1024;

/// Spotreba procesu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Milisekundy procesora od spustenia.
    pub cpu: u64,
    /// Vlastná pamäť v bajtoch.
    pub memory: u64,
    /// Zapísané bajty.
    pub written: u64,
}

/// Zaťaženie celého počítača.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Load {
    /// Čas všetkých jadier a koľko z neho nemali čo robiť, v milisekundách od štartu Windows.
    pub total: u64,
    /// Nečinnosť.
    pub idle: u64,
    /// Voľná pamäť v bajtoch.
    pub free_memory: u64,
}

/// Čo treba od Windows. Všetko iba číta.
pub trait World {
    /// Táto chvíľa.
    fn now(&self) -> Moment;

    /// Procesy, ktoré práve bežia.
    fn processes(&mut self) -> Result<Vec<Running>, String>;

    /// Či sa proces volá ako ZORA. Kto si jej názov požičia, dosiahne iba to, že Dohľad beží dlhšie.
    fn is_zora(&self, name: &str) -> bool;

    /// Otvorí proces, podrží ho, aby jeho číslo nedostal iný, a povie, či má práva správcu. `None`, keď sa
    /// otvoriť nedá alebo to Windows nepovie.
    fn open(&mut self, id: u32) -> Option<bool>;

    /// Pustí skončený proces a vráti jeho kód.
    fn close(&mut self, id: u32) -> Option<u32>;

    /// Spotreba procesu, aj Dohľadu samého.
    fn usage(&mut self, id: u32) -> Option<Usage>;

    /// Či okno procesu odpovedá; `None`, keď žiadne nemá.
    fn responds(&mut self, id: u32) -> Option<bool>;

    /// Zaťaženie počítača.
    fn load(&mut self) -> Option<Load>;

    /// Voľné miesto na disku s Windows v bajtoch.
    fn free_space(&mut self) -> Option<u64>;

    /// Prečíta jednu oblasť snímky.
    fn read(&mut self, area: Area) -> Result<Facts, String>;

    /// Zmeny, ktoré má ZORA v záznamoch.
    fn own(&mut self) -> Vec<Own>;

    /// Začne odoberať denník udalostí. Chyba je dôvod pre človeka.
    fn subscribe(&mut self, channel: &'static Channel) -> Result<(), String>;

    /// Udalosti, ktoré v denníku už sú, od najnovšej, najviac `max` a iba kým ich `wanted` chce.
    fn history(
        &mut self,
        channel: &Channel,
        max: usize,
        wanted: &dyn Fn(&Event) -> bool,
    ) -> Result<Vec<Event>, String>;

    /// Nové udalosti z denníka, ktorý sa odoberá.
    fn events(&mut self, channel: &'static Channel, max: usize) -> Result<Vec<Event>, String>;
}

/// Čo sa sleduje a kam si Dohľad ukladá pamäť.
pub struct Subject<'a> {
    /// Číslo Dohľadu samého.
    pub own: u32,
    /// Číslo ZORY, ktorá ho spustila.
    pub root: u32,
    /// Priečinok ZORY v profile konta.
    pub data: PathBuf,
    /// Katalóg s programami po štarte.
    pub catalog: &'a [Setting],
    /// Riadky na začiatok súboru.
    pub head: Vec<String>,
}

/// Bežiaci Dohľad.
pub struct Watch<'a> {
    world: &'a mut dyn World,
    out: Output,
    text: Cleaner,
    subject: Subject<'a>,
    flood: Flood,
    processes: Processes,
    /// Posledné prečítané číslo záznamu v každom denníku.
    records: BTreeMap<String, u64>,
    /// Denníky, ktoré sa odoberajú.
    channels: Vec<&'static Channel>,
    /// Stav na začiatku a naposledy.
    first: Snapshot,
    last: Snapshot,
    /// Záznamy ZORY v čase poslednej snímky.
    own: Vec<Own>,
    /// Záznamy, ku ktorým zmena pri poslednej snímke ešte chýbala, a tie, ktoré sa práve asi vracali.
    doubts: Vec<Own>,
    unfinished: Vec<Own>,
    /// Kto urobil poslednú zmenu položky.
    marks: BTreeMap<(Area, String), Mark>,
    /// Kedy sa čítali staré udalosti; čo je staršie, mohlo prísť aj druhýkrát.
    opened: u64,
    /// Denníky, ktoré sa prestali dať čítať a už sa to povedalo.
    unreadable: BTreeSet<&'static str>,
    /// Kedy bola posledná snímka a či odvtedy bežal inštalátor ZORY.
    looked: u64,
    installer: bool,
    /// Kedy sa naposledy zapísalo porovnanie pred vypnutím.
    shutdown: Option<u64>,
    begun: Moment,
    before: Moment,
    free: Option<u64>,
    meter: Meter,
    totals: Totals,
}

/// Spotreba naposledy a najviac.
#[derive(Default)]
struct Meter {
    due: u64,
    written_at: u64,
    shown: Usage,
    peak: u64,
    own_peak: u64,
    load: Load,
    shown_load: Option<(u64, u64)>,
    /// Odkedy okno neodpovedá.
    silent: Option<u64>,
}

/// Čísla do prehľadu.
#[derive(Default)]
struct Totals {
    started: u32,
    ended: u32,
    events: u32,
    errors: u32,
    silent: u64,
}

impl<'a> Watch<'a> {
    /// Napíše hlavičku. Pracovať začne až [`Self::begin`].
    pub fn new(
        world: &'a mut dyn World,
        mut out: Output,
        text: Cleaner,
        subject: Subject<'a>,
    ) -> Self {
        let now = world.now();
        for line in &subject.head {
            out.head(line);
        }
        for line in HEAD {
            out.head(line);
        }
        out.line(now, "dohľad", "začiatok", "Dohľad beží.", Weight::Vital);
        Self {
            world,
            out,
            text,
            flood: Flood::default(),
            processes: Processes::default(),
            records: BTreeMap::new(),
            channels: Vec::new(),
            first: Snapshot::default(),
            last: Snapshot::default(),
            own: Vec::new(),
            doubts: Vec::new(),
            unfinished: Vec::new(),
            marks: BTreeMap::new(),
            opened: now.time,
            unreadable: BTreeSet::new(),
            looked: now.uptime,
            installer: false,
            shutdown: None,
            begun: now,
            before: now,
            free: None,
            meter: Meter::default(),
            totals: Totals::default(),
            subject,
        }
    }

    /// Čo už beží, čo sa stalo medzi behmi, a prvá snímka.
    pub fn begin(&mut self) {
        // Procesy prvé: čo vznikne počas pomalších častí, sa inak nespozná ako nové.
        let (own, root) = (self.subject.own, self.subject.root);
        match Processes::begin(self.world, &self.text, own, root) {
            Err(problem) => self.trouble("procesy sa nedajú čítať", &problem),
            Ok(processes) => {
                self.processes = processes;
                let count = self.processes.count();
                self.note("proces", "začiatok", &format!("beží {count} procesov"));
            }
        }
        let memory = self.recall();
        self.open_events(memory.as_ref());
        self.own = self.world.own();
        let first = self.read_all();
        if let Some(memory) = &memory {
            self.between(memory, &first);
        }
        self.free = self.world.free_space();
        let free = self.free.map_or_else(String::new, |free| {
            format!(", na disku s Windows je voľných {} MB", free / MB)
        });
        let took = self.world.now().uptime.saturating_sub(self.begun.uptime);
        let counts = first.counts();
        self.note(
            "snímka",
            "začiatok",
            &format!("{counts}{free}; prečítaná {} od začiatku", lasted(took)),
        );
        if let Some(facts) = first.area(Area::Computer) {
            let facts: Vec<String> = facts
                .values()
                .map(|fact| format!("{}: {}", fact.label, fact.text))
                .collect();
            self.note("snímka", "počítač", &facts.join(", "));
        }
        self.first = first.clone();
        self.last = first;
        let now = self.world.now();
        self.looked = now.uptime;
        self.before = now;
        self.remember(false);
    }

    /// Jedno kolo. Vráti, či ešte žije niektorá časť ZORY.
    pub fn tick(&mut self) -> bool {
        let now = self.world.now();
        self.check_rest(now);
        self.check_clock(now);
        self.look_at_processes(now.uptime);
        self.take_events(NEW_EVENTS);
        if now.uptime >= self.meter.due {
            self.meter.due = now.uptime + METER;
            self.measure(now.uptime);
        }
        self.tell_skipped(false);
        self.out.settle(now.uptime);
        // Snímka trvá dlhšie, to ešte nie je spánok počítača.
        self.check_clock(self.world.now());
        self.processes.is_zora_alive()
    }

    /// Koniec: posledná snímka, celkové porovnanie a prehľad.
    pub fn finish(&mut self, why: &str) {
        self.note("dohľad", "koniec", why);
        self.look_at_processes(self.world.now().uptime);
        self.take_events(NEW_EVENTS);
        self.look(LAST, "posledná snímka");
        self.tell_skipped(true);
        self.compare_all("Čo sa zmenilo od začiatku po koniec");
        self.sum_up();
        self.remember(true);
    }

    /// Posledný riadok; súbory sa zavrú.
    pub fn close(self) {
        let now = self.world.now();
        self.out.end(now);
    }

    /// Zapíše vlastný pád alebo inú chybu Dohľadu.
    pub fn trouble(&mut self, what: &str, error: &str) {
        let error = self.text.text(error);
        self.line(
            "dohľad",
            "CHYBA",
            &format!("{what}: {error}"),
            Weight::Vital,
        );
    }

    fn line(&mut self, source: &str, kind: &str, text: &str, weight: Weight) {
        let now = self.world.now();
        self.out.line(now, source, kind, text, weight);
    }

    fn note(&mut self, source: &str, kind: &str, text: &str) {
        self.line(source, kind, text, Weight::Plain);
    }

    // ---- pamäť a čas medzi behmi ----

    fn recall(&mut self) -> Option<Memory> {
        match Memory::read(&self.subject.data) {
            Ok(memory) => memory,
            Err(error) => {
                self.trouble("pamäť z minula sa nedá použiť", &error);
                None
            }
        }
    }

    fn remember(&mut self, finished: bool) {
        let memory = Memory::new(
            self.world.now(),
            finished,
            self.records.clone(),
            self.last.clone(),
        );
        if let Err(error) = memory.save(&self.subject.data) {
            self.trouble("pamäť do ďalšieho spustenia sa neuložila", &error);
        }
    }

    /// Čo sa stalo, odkedy Dohľad naposledy bežal.
    fn between(&mut self, memory: &Memory, now: &Snapshot) {
        let moment = self.world.now();
        let started = moment.time.saturating_sub(moment.uptime);
        let mut text = format!("minulý Dohľad bol {}", utc(memory.at.time));
        if !memory.finished {
            text.push_str(" a nemá koniec: ukončil ho Windows, výpadok alebo iný program");
        }
        // Hodiny sa mohli medzitým posunúť, čas od štartu nie.
        if memory.at.uptime > moment.uptime || started > memory.at.time {
            text.push_str(&format!("; Windows sa odvtedy spustil {}", utc(started)));
        }
        self.line("medzi", "behmi", &text, Weight::Vital);
        let evidence = Evidence {
            before: &[],
            after: &self.own,
            installer: false,
            choices: &|area, key| choices(self.subject.catalog, area, key),
        };
        let changes = compare(&memory.snapshot, now, &evidence);
        // Texty zo súboru konta mohol niekto prepísať.
        let changes: Vec<Change> = changes
            .into_iter()
            .map(|change| Change {
                label: self.text.path(&change.label),
                from: self.text.text(&change.from),
                ..change
            })
            .collect();
        self.tell_changes("medzi", &changes);
    }

    // ---- udalosti Windows ----

    fn open_events(&mut self, memory: Option<&Memory>) {
        let now = self.world.now().time;
        let mut old = Vec::new();
        let (mut read, mut failed) = (Vec::new(), Vec::new());
        for channel in &CHANNELS {
            // Odber prvý, aby medzi ním a starými udalosťami nič nechýbalo; dvakrát sa nezapíše nič.
            if let Err(error) = self.world.subscribe(channel) {
                failed.push(format!("{} – {error}", channel.label));
                continue;
            }
            read.push(channel.label);
            self.channels.push(channel);
            let known = memory.and_then(|memory| memory.records.get(channel.name));
            let newest = Cell::new(None);
            let events = self.world.history(channel, OLD_EVENTS, &|event| {
                let first = newest.get().unwrap_or(event.record);
                newest.set(Some(first));
                // Vymazaný denník čísluje záznamy odznova.
                match known.filter(|known| first >= **known) {
                    Some(known) => event.record > *known,
                    None => event.time + BACK >= now,
                }
            });
            if let Some(newest) = newest.get() {
                self.records.insert(channel.name.to_owned(), newest);
            }
            match events {
                Ok(events) => old.extend(events.into_iter().map(|event| (channel, event))),
                Err(error) => failed.push(format!("{}, staršie udalosti – {error}", channel.label)),
            }
        }
        self.note(
            "windows",
            "denníky",
            &format!("číta sa: {}", read.join(", ")),
        );
        if !failed.is_empty() {
            self.note(
                "windows",
                "denníky",
                &format!("nečíta sa: {}", failed.join("; ")),
            );
        }
        self.opened = self.world.now().time;
        if old.is_empty() {
            return;
        }
        let since = if memory.is_some() {
            "od minulého Dohľadu"
        } else {
            "za posledných 15 minút"
        };
        self.note("medzi", "behmi", &format!("udalosti Windows {since}:"));
        old.sort_by_key(|(_, event)| event.time);
        for (channel, event) in old {
            self.tell_event("medzi", channel, &event);
        }
    }

    fn take_events(&mut self, max: usize) {
        let mut shutdown = false;
        let channels = self.channels.clone();
        for channel in channels {
            let events = match self.world.events(channel, max) {
                Ok(events) => events,
                Err(error) => {
                    if self.unreadable.insert(channel.name) {
                        self.trouble(&format!("denník {} sa nedá čítať", channel.label), &error);
                    }
                    continue;
                }
            };
            for event in events {
                let last = self.records.entry(channel.name.to_owned()).or_default();
                // Neskôr môže byť číslo menšie, iba keď niekto denník vymazal.
                if event.record <= *last && event.time <= self.opened {
                    continue;
                }
                *last = event.record;
                shutdown |= event.is_shutdown();
                self.tell_event("windows", channel, &event);
            }
        }
        if shutdown {
            self.expect_shutdown();
        }
    }

    /// Windows sa ide vypnúť a Dohľad pri tom ukončí. Porovnanie sa preto zapíše hneď, z poslednej snímky:
    /// na novú už nemusí byť čas. Keby sa vypnutie zrušilo, sleduje sa ďalej.
    fn expect_shutdown(&mut self) {
        let now = self.world.now().uptime;
        // O jednom vypnutí hovorí viac udalostí.
        if self
            .shutdown
            .is_some_and(|told| now.saturating_sub(told) < SHUTDOWN)
        {
            return;
        }
        self.shutdown = Some(now);
        self.compare_all("Čo sa zmenilo od začiatku po poslednú snímku");
        self.remember(false);
        let text = "Windows sa ide vypnúť alebo reštartovať. Porovnanie vyššie je z poslednej snímky; ak tu \
                    už nič nenasleduje, Dohľad ukončil Windows.";
        self.line("dohľad", "POZOR", text, Weight::Vital);
    }

    fn tell_event(&mut self, source: &'static str, channel: &Channel, event: &Event) {
        self.totals.events += 1;
        self.totals.errors += u32::from(matches!(event.level, 1 | 2));
        let now = self.world.now();
        let text = format!("{}: {}", channel.label, event.describe(&self.text));
        let (allowed, weight) = if event.is_vital() {
            let allowed = self.flood.allows_vital(source, &text, now.uptime);
            (allowed, Weight::Vital)
        } else {
            let allowed = self.flood.allows(source, &event.sameness(), now.uptime);
            (allowed, Weight::Plain)
        };
        if !allowed {
            return;
        }
        // Prvé dva stĺpce sú čas udalosti, nie čas, keď ju Dohľad prečítal.
        let back = now.time.saturating_sub(event.time);
        let at = Moment {
            time: event.time,
            uptime: now.uptime.saturating_sub(back),
        };
        self.out.line(at, source, event.severity(), &text, weight);
    }

    // ---- procesy ----

    fn look_at_processes(&mut self, now: u64) {
        let news = match self.processes.look(self.world, &self.text, now) {
            Ok(news) => news,
            Err(error) => {
                if self.flood.allows("proces", "chyba", now) {
                    self.trouble("procesy sa nedajú čítať", &error);
                }
                return;
            }
        };
        let helper = self.processes.of(&[Kind::Helper, Kind::Installer]);
        for item in news {
            self.tell_process(&item, now, helper.is_empty());
        }
    }

    fn tell_process(&mut self, item: &News, now: u64, alone: bool) {
        if item.started {
            self.totals.started += 1;
        } else {
            self.totals.ended += 1;
        }
        let kind = if item.started { "nový" } else { "koniec" };
        let ours = matches!(
            item.kind,
            Kind::Zora | Kind::Helper | Kind::Installer | Kind::Consent | Kind::Msi
        );
        let mut text = item.text.clone();
        if item.kind == Kind::Msi && item.started && alone {
            text.push_str(", skrytá časť ZORY pritom nebeží: inštaluje niekto iný");
        }
        if ours {
            self.line("proces", kind, &text, Weight::Vital);
        } else if self
            .flood
            .allows("proces", &format!("{} {kind}", item.name), now)
        {
            self.note("proces", kind, &text);
        }
        match (item.kind, item.started) {
            // Kým sa Windows pýta, je čas na snímku tesne pred zmenou.
            (Kind::Consent | Kind::Helper, true) => {
                if now.saturating_sub(self.looked) > FRESH {
                    self.look("snímka", "pred zmenami skrytej časti");
                }
            }
            (Kind::Installer, true) => self.installer = true,
            (Kind::Helper, false) => self.look("snímka", "po skončení skrytej časti"),
            _ => {}
        }
    }

    // ---- snímky ----

    fn read_all(&mut self) -> Snapshot {
        let mut snapshot = Snapshot::default();
        for area in Area::ALL {
            match self.world.read(area) {
                Ok(facts) => {
                    snapshot.0.insert(area, facts);
                }
                Err(error) => {
                    let now = self.world.now().uptime;
                    if self.flood.allows("snímka", area.name(), now) {
                        self.trouble(&format!("nedajú sa prečítať {}", area.name()), &error);
                    }
                }
            }
        }
        snapshot
    }

    /// Nová snímka a čo sa zmenilo od poslednej.
    fn look(&mut self, kind: &str, when: &str) {
        let start = self.world.now().uptime;
        // Záznam si ZORA robí pred zmenou, preto sa číta až po stave: inak by zmene chýbal.
        let new = self.read_all();
        let after = self.world.own();
        let evidence = Evidence {
            before: &self.own,
            after: &after,
            installer: self.installer,
            choices: &|area, key| choices(self.subject.catalog, area, key),
        };
        let changes = compare(&self.last, &new, &evidence);
        let unseen = evidence.unseen(&new, &self.doubts);
        let unfinished = evidence.unfinished(&new, &changes);
        let end = self.world.now().uptime;
        self.note(
            "snímka",
            kind,
            &format!("{when}; trvala {}", lasted(end.saturating_sub(start))),
        );
        for change in &changes {
            let place = (change.area, change.key.clone());
            self.marks.insert(place, change.mark.clone());
        }
        self.tell_changes("snímka", &changes);
        self.correct_returned(&new, &after, &changes);
        self.tell_unseen(&new, unseen, kind == LAST);
        self.unfinished = unfinished;
        self.last = new;
        self.own = after;
        self.installer = !self.processes.of(&[Kind::Installer]).is_empty();
        self.looked = end;
        self.remember(false);
    }

    /// Snímka mohla zachytiť vrátenú zmenu skôr, než ZORA zmazala jej záznam, a vtedy vyzerala ako cudzia.
    fn correct_returned(&mut self, new: &Snapshot, after: &[Own], changes: &[Change]) {
        for own in std::mem::take(&mut self.unfinished) {
            let Some(place) = own.place.clone().filter(|_| !after.contains(&own)) else {
                continue;
            };
            if changes
                .iter()
                .all(|change| (change.area, &change.key) != (place.0, &place.1))
            {
                let mark = Mark::Returned(own.choice);
                let (label, _) = self.described(new, &place);
                let text = format!(
                    "[{}] {label}: pôvod z minulej snímky je týmto opravený",
                    mark.text()
                );
                self.line("snímka", "zmena", &text, Weight::Kept);
                self.marks.insert(place, mark);
            }
        }
    }

    /// Čo ZORA ohlásila a na počítači to nie je. Povie sa, až keď to tak je v dvoch snímkach za sebou alebo
    /// v poslednej: vtedy už ZORA nebeží a jej zmeny sú dokončené.
    fn tell_unseen(&mut self, new: &Snapshot, unseen: Vec<Own>, is_last: bool) {
        let doubts = std::mem::take(&mut self.doubts);
        for own in unseen {
            let text = match &own.place {
                Some(_) if !is_last && !doubts.contains(&own) => {
                    self.doubts.push(own);
                    continue;
                }
                Some(place) => {
                    let (label, now) = self.described(new, place);
                    let choice = &own.choice;
                    format!("[ZORA ohlásila, Dohľad nevidel] {choice}: {label}, teraz: {now}")
                }
                None => format!(
                    "{}: ZORA zmenu ohlásila, toto miesto Dohľad nečíta",
                    own.choice
                ),
            };
            self.line("snímka", "POZOR", &text, Weight::Vital);
        }
    }

    /// Názov položky a čo o nej hovorí nová snímka. Čo z nej zmizlo, má názov v niektorej staršej.
    fn described(&self, new: &Snapshot, (area, key): &(Area, String)) -> (String, String) {
        let find = |from: &Snapshot| from.area(*area).and_then(|facts| facts.get(key)).cloned();
        let now = find(new);
        let known = now
            .clone()
            .or_else(|| find(&self.last))
            .or_else(|| find(&self.first));
        (
            known.map_or_else(|| key.clone(), |fact| fact.label),
            now.map_or_else(|| MISSING.to_owned(), |fact| fact.text),
        )
    }

    /// Zmeny po riadkoch; služby, ktoré sa iba spustili alebo zastavili, spolu.
    fn tell_changes(&mut self, source: &str, changes: &[Change]) {
        let (running, others): (Vec<&Change>, Vec<&Change>) = changes
            .iter()
            .partition(|change| change.area == Area::Running);
        for change in others.iter().take(MAX_CHANGES) {
            self.line(source, "zmena", &change.text(), Weight::Kept);
        }
        if others.len() > MAX_CHANGES {
            let rest = others.len() - MAX_CHANGES;
            self.note(source, "zmena", &format!("a ešte {rest} ďalších"));
        }
        for (word, state) in [("spustili sa", RUNS), ("zastavili sa", STANDS)] {
            let names: Vec<&str> = running
                .iter()
                // Nová služba, ktorá stojí, sa nezastavila.
                .filter(|change| change.to == state && (state == RUNS || change.from != MISSING))
                .map(|change| {
                    change
                        .label
                        .strip_prefix("služba ")
                        .unwrap_or(&change.label)
                })
                .take(MAX_CHANGES)
                .collect();
            if !names.is_empty() {
                self.note(source, "služby", &format!("{word}: {}", names.join(", ")));
            }
        }
    }

    /// Porovnanie začiatku s poslednou snímkou, zoradené podľa pôvodu.
    fn compare_all(&mut self, title: &str) {
        let nobody = Evidence {
            before: &[],
            after: &self.own,
            installer: false,
            choices: &|area, key| choices(self.subject.catalog, area, key),
        };
        let mut changes = compare(&self.first, &self.last, &nobody);
        for change in &mut changes {
            if let Some(mark) = self.marks.get(&(change.area, change.key.clone())) {
                change.mark = mark.clone();
            }
        }
        let changes: Vec<Change> = changes
            .into_iter()
            .filter(|change| change.area != Area::Running)
            .collect();
        self.out.head("");
        self.out.head(&format!("===== {title} ====="));
        self.out.head(
            "Pôvodca je odvodený z miesta, z času a zo záznamu ZORY; kto zmenu naozaj urobil, sa bez práv \
             správcu zistiť nedá.",
        );
        let ours = |mark: &Mark| matches!(mark, Mark::Zora(_) | Mark::Returned(_));
        for (title, wanted) in [
            ("ZORA", &ours as &dyn Fn(&Mark) -> bool),
            ("inštalátor spustený ZOROU", &|mark| {
                *mark == Mark::Installer
            }),
            ("mimo ZORY", &|mark| matches!(mark, Mark::Outside(_))),
        ] {
            let own: Vec<&Change> = changes
                .iter()
                .filter(|change| wanted(&change.mark))
                .collect();
            self.out.head(&format!("--- {title}: {} ---", own.len()));
            for change in own.iter().take(MAX_CHANGES) {
                self.out.head(&format!("    {}", change.text()));
            }
            if own.len() > MAX_CHANGES {
                self.out
                    .head(&format!("    a ešte {}", own.len() - MAX_CHANGES));
            }
        }
        self.out.head("");
    }

    fn sum_up(&mut self) {
        let now = self.world.now();
        let ran = now.uptime.saturating_sub(self.begun.uptime);
        let Totals {
            started,
            ended,
            events,
            errors,
            silent,
        } = self.totals;
        self.note(
            "dohľad",
            "prehľad",
            &format!(
                "bežal {}; nových procesov {started}, skončených {ended}; udalostí Windows {events}, z toho \
                 chýb {errors}; ZORA mala najviac {} MB pamäte, okno neodpovedalo {}",
                lasted(ran),
                self.meter.peak / MB,
                lasted(silent)
            ),
        );
        if let (Some(before), Some(after)) = (self.free, self.world.free_space()) {
            let (before, after) = (before / MB, after / MB);
            self.note(
                "dohľad",
                "prehľad",
                &format!("voľné miesto na disku s Windows: {before} MB → {after} MB"),
            );
        }
        if let Some(usage) = self.world.usage(self.subject.own) {
            let peak = self.meter.own_peak.max(usage.memory);
            // Desatiny percenta jedného jadra.
            let share = usage.cpu * 1000 / ran.max(1);
            self.note(
                "dohľad",
                "spotreba",
                &format!(
                    "Dohľad sám: procesor {} ms, {},{} % jedného jadra, pamäť najviac {} MB",
                    usage.cpu,
                    share / 10,
                    share % 10,
                    peak / MB
                ),
            );
        }
    }

    // ---- hodiny, spotreba a okno ----

    fn check_rest(&mut self, now: Moment) {
        let passed = now.uptime.saturating_sub(self.before.uptime);
        if passed > LATE {
            let text = format!(
                "Dohľad {} nebežal: počítač spal alebo nestíhal",
                lasted(passed)
            );
            self.line("dohľad", "POZOR", &text, Weight::Vital);
        }
    }

    fn check_clock(&mut self, now: Moment) {
        let passed = now.uptime.saturating_sub(self.before.uptime);
        let expected = self.before.time + passed;
        let moved = now.time.abs_diff(expected);
        if moved > CLOCK {
            let way = if now.time > expected {
                "dopredu"
            } else {
                "dozadu"
            };
            let text = format!("hodiny počítača sa posunuli {way} o {}", lasted(moved));
            self.line("dohľad", "hodiny", &text, Weight::Vital);
        }
        self.before = now;
    }

    fn measure(&mut self, now: u64) {
        let mut sum = Usage::default();
        for id in self.processes.of(&[Kind::Zora, Kind::Helper, Kind::Part]) {
            let usage = self.world.usage(id).unwrap_or_default();
            sum.cpu += usage.cpu;
            sum.memory += usage.memory;
            sum.written += usage.written;
        }
        self.meter.peak = self.meter.peak.max(sum.memory);
        if let Some(own) = self.world.usage(self.subject.own) {
            self.meter.own_peak = self.meter.own_peak.max(own.memory);
        }
        self.check_window(now);
        if now.saturating_sub(self.meter.written_at) < METER_LINE {
            return;
        }
        let shown = self.meter.shown;
        let changed = sum.memory.abs_diff(shown.memory) > shown.memory / 5 + 10 * MB
            || sum.cpu.saturating_sub(shown.cpu) > METER_LINE / 10;
        if changed {
            self.note(
                "stav",
                "ZORA",
                &format!(
                    "pamäť {} MB, procesor spolu {}, zapísala {} MB",
                    sum.memory / MB,
                    lasted(sum.cpu),
                    sum.written / MB
                ),
            );
            self.meter.shown = sum;
            self.meter.written_at = now;
        }
        self.measure_computer(now);
    }

    fn measure_computer(&mut self, now: u64) {
        let Some(load) = self.world.load() else {
            return;
        };
        let before = std::mem::replace(&mut self.meter.load, load);
        let total = load.total.saturating_sub(before.total);
        if before.total == 0 || total == 0 {
            return;
        }
        let idle = load.idle.saturating_sub(before.idle).min(total);
        let (busy, free) = ((total - idle) * 100 / total, load.free_memory / MB);
        let changed = self.meter.shown_load.is_none_or(|(old_busy, old_free)| {
            busy.abs_diff(old_busy) >= 30 || free.abs_diff(old_free) > old_free / 4
        });
        if changed {
            self.note(
                "stav",
                "počítač",
                &format!("procesor {busy} %, voľná pamäť {free} MB"),
            );
            self.meter.shown_load = Some((busy, free));
            self.meter.written_at = now;
        }
    }

    fn check_window(&mut self, now: u64) {
        let windows = self.processes.of(&[Kind::Zora]);
        let silent = windows
            .into_iter()
            .any(|id| self.world.responds(id) == Some(false));
        match (silent, self.meter.silent) {
            (true, None) => {
                self.meter.silent = Some(now);
                self.line("stav", "POZOR", "okno ZORY neodpovedá", Weight::Vital);
            }
            (false, Some(since)) => {
                self.meter.silent = None;
                let lasted_for = now.saturating_sub(since);
                self.totals.silent += lasted_for;
                let text = format!("okno ZORY znova odpovedá, mlčalo {}", lasted(lasted_for));
                self.line("stav", "okno", &text, Weight::Vital);
            }
            _ => {}
        }
    }

    fn tell_skipped(&mut self, all: bool) {
        let now = self.world.now().uptime;
        for skipped in self.flood.skipped(now, all) {
            let what = if skipped.what.is_empty() {
                "rôznych riadkov bolo priveľa".to_owned()
            } else {
                self.text.name(&skipped.what)
            };
            let text = format!("{what}: ešte {}×, nezapísané", skipped.times);
            self.note(skipped.source, "opakuje sa", &text);
        }
    }
}

/// Čo treba vedieť na čítanie súboru.
const HEAD: [&str; 7] = [
    "Stĺpce: čas od štartu Windows v milisekundách (nula je pred ním), svetový čas (UTC), zdroj, druh, text. \
     Ten istý čas od štartu je v hlavičke denníka ZORY.",
    "Udalosť Windows má svoj vlastný čas, preto riadky nie sú zoradené presne podľa času. Proces, zmena a \
     stav majú čas, keď si ich Dohľad všimol: proces do sekundy, zmenu až pri ďalšej snímke.",
    "Dohľad iba číta a beží bez práv správcu. Nevidí: kto presne zapísal do registra alebo na disk, denník \
     Security, úlohy iných kont, zmeny súborov, proces kratší než sekunda.",
    "Značky pôvodu: [ZORA voľba] má ju v zázname a je to tak; [ZORA ohlásila, Dohľad nevidel]; \
     [inštalátor spustený ZOROU]; [mimo ZORY]. Pôvodca je odvodený z miesta a času, nie zistený.",
    "Nie je tu príkazový riadok, heslo, adresa, cesta v sieti, meno konta, názov počítača ani názov okna.",
    "Rovnaké riadky v jednej minúte sa po piatom iba spočítajú; pri chybách rozhoduje celý text riadka.",
    "",
];
