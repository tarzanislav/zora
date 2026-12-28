//! Podrobný denník: čo človek v okne robil, čo pritom robil program, ako dlho to trvalo a čo zlyhalo.
//! Je pre toho, kto hľadá chybu a pri počítači nebol. Zmeny nastavení má záznam behu
//! ([`crate::log`]), denník naň iba odkáže.
//!
//! Každý riadok dostane Windows hneď, takže ostane aj po páde programu. Výnimkou sú riadky, ktoré prídu,
//! kým sa predošlé vynucujú na disk: chvíľu čakajú v pamäti a keby program práve vtedy niekto násilne
//! ukončil, stratia sa. Výpadok prúdu prežije iba to, čo sa vynútilo. Nie je v ňom heslo, text z poľa, meno
//! konta ani počítača a cesta v sieti: premenlivý text prejde cez [`Hidden`]. Čo pošle stránka, tomu sa
//! neverí, má pevný limit dĺžky aj počtu.
//!
//! Denník sa dá vypnúť. Potom vznikne súbor, iba keď program spadne alebo sa okno neotvorí.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::panic::{self, AssertUnwindSafe, PanicHookInfo, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use zora_core::choice::Choice;
pub use zora_core::hidden::cut;
use zora_core::startup::{Found, Item};
use zora_watch::files::Slow;
use zora_watch::memory::Memory;
use zora_watch::output;

use crate::log::{Hidden, create_with, dated, forget_old, is_dated, listed, read, safe};
use crate::run::{Host, Progress, Summary};
use crate::view::{Finding, Kind};
use crate::{open, profiles, program, site};

/// Začiatok názvu súboru.
const PREFIX: &str = "dennik";
/// Koľko denníkov sa uchová.
const KEEP: usize = 10;
/// Najväčší denník v bajtoch.
pub const LIMIT: usize = 512 * 1024;
/// Koľko z neho ostáva na pád a na koniec.
const RESERVE: usize = 32 * 1024;
/// Najdlhší cudzí text na jednom riadku, v znakoch.
const MAX_TEXT: usize = 4000;
/// Najdlhší text a najviac chýb od stránky.
const MAX_PAGE_TEXT: usize = 2000;
const MAX_PAGE_ERRORS: u32 = 20;
/// Najdlhší text tlačidla.
const MAX_LABEL: usize = 80;
/// Koľko pádov sa zapíše; zvyšok by bol ten istý dokola.
const MAX_PANICS: u32 = 5;
/// Ako dlho sa na konci čaká na kópiu vedľa programu a na zápis na disk.
const PATIENCE: Duration = Duration::from_secs(2);
/// Ako dlho naň čaká beh, skôr než začne niečo meniť.
const SETTLE: Duration = Duration::from_secs(1);

/// Posledný riadok denníka, ktorý sa skončil normálne.
const END: &str = "Koniec denníka.";
/// Čím sa začína riadok s chybou a s pádom. Hľadá ich správa pre vývojára.
const TROUBLE: &str = "CHYBA";
const PANIC: &str = "PÁD";

/// Súbor v priečinku konta, ktorý hovorí, že denník je vypnutý. Nič v ňom nie je.
const OFF: &str = "dennik-vypnuty";

const CRASHED: &str = "ZORA pri tom urobila vlastnú chybu. Vytvor správu pre vývojára v ponuke \
                       Nastavenia.";

static DIARY: Mutex<Option<Diary>> = Mutex::new(None);
/// Texty, s ktorými program práve pracuje, lebo ich človek napísal do polí. Pozri [`Typing`].
static TYPED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Kedy sa program spustil.
static START: OnceLock<Instant> = OnceLock::new();
/// Či okno už žije. Pád jeho vlákna potom treba človeku povedať, okno po ňom zmizne.
static WINDOW: AtomicBool = AtomicBool::new(false);
/// Či sa stránka ohlásila.
static PAGE: AtomicBool = AtomicBool::new(false);

/// Kam sa píše.
#[derive(Debug, Clone)]
struct Place {
    data: PathBuf,
    beside: Option<PathBuf>,
    computer: String,
}

/// Denník jedného spustenia.
#[derive(Debug)]
pub struct Diary {
    start: Instant,
    place: Place,
    hidden: Hidden,
    /// Programy po štarte, ktoré program v počítači našiel.
    startup: Vec<Item>,
    /// Riadky na začiatku každého súboru.
    head: Vec<String>,
    on: bool,
    file: Option<Open>,
    panics: u32,
    page_errors: u32,
    /// Koľko bajtov zapísala stránka.
    page_size: usize,
    /// Posledná činnosť človeka a koľkokrát sa hneď zopakovala.
    last: (String, u32),
    /// Posledný úplný výsledok zisťovania.
    found: String,
}

/// Rozpísaný súbor. Text je aj v pamäti, správu tak ide vytvoriť, aj keď sa na disk zapisovať nedá.
#[derive(Debug)]
struct Open {
    name: String,
    text: String,
    file: Option<(File, PathBuf)>,
    copy: Option<Slow>,
    full: bool,
    /// Riadky, ktoré prišli, kým sa predošlé vynucovali na disk.
    waiting: String,
    saving: Arc<Saving>,
    /// Medzi čakajúcimi je dôležitý riadok.
    again: bool,
}

/// Vynútený zápis na disk vo vlastnom vlákne. Na zaneprázdnenom disku trvá aj sekundy a okno pritom
/// nesmie čakať.
#[derive(Debug, Default)]
struct Saving {
    busy: Mutex<bool>,
    done: Condvar,
}

impl Saving {
    fn is_busy(&self) -> bool {
        *open(&self.busy)
    }

    fn set(&self, busy: bool) {
        *open(&self.busy) = busy;
        self.done.notify_all();
    }

    /// Počká, kým je na disku všetko, čo sa zapísalo doteraz; najviac `limit`.
    fn wait(&self, limit: Duration) {
        let busy = open(&self.busy);
        let _ = self.done.wait_timeout_while(busy, limit, |busy| *busy);
    }
}

impl Open {
    /// Zapíše čakajúce riadky. Kým sa predošlé vynucujú, Windows by na zápis do toho istého súboru čakal.
    fn write_waiting(&mut self) {
        if self.saving.is_busy() {
            return;
        }
        let waiting = std::mem::take(&mut self.waiting);
        if let Some((file, _)) = &mut self.file
            && !waiting.is_empty()
            && file.write_all(waiting.as_bytes()).is_err()
        {
            self.file = None;
        }
        if std::mem::take(&mut self.again) {
            self.save();
        }
    }

    /// Dopíše všetko a počká, kým je to na disku; najviac dvakrát `limit`.
    fn settle(&mut self, limit: Duration) {
        self.saving.wait(limit);
        self.write_waiting();
        self.saving.wait(limit);
    }

    /// Začne vynucovať zápis na disk a nečaká naň.
    fn save(&mut self) {
        if self.saving.is_busy() {
            self.again = true;
            return;
        }
        let file = self.file.as_ref().map(|(file, _)| file.try_clone());
        let Some(Ok(file)) = file else {
            return;
        };
        self.saving.set(true);
        let saving = self.saving.clone();
        std::thread::spawn(move || {
            // Nepodarený zápis nič nemení, riadky už Windows má.
            let _ = file.sync_data();
            drop(file);
            saving.set(false);
            with(|diary| {
                if let Some(open) = &mut diary.file {
                    open.write_waiting();
                }
            });
        });
    }
}

/// Založí kópiu vedľa programu a na oboch miestach zmaže staré denníky.
fn copy(place: Place, name: String) -> Slow {
    Slow::start(move || {
        forget_old(&place.data, PREFIX, &place.computer, KEEP);
        let beside = place.beside.as_ref()?;
        match create(beside, &name) {
            Ok((file, _)) => {
                forget_old(beside, PREFIX, &place.computer, KEEP);
                Some(file)
            }
            Err(error) => {
                foreign("kópia vedľa programu nebude: ", &error.to_string());
                None
            }
        }
    })
}

fn create(parent: &Path, name: &str) -> io::Result<(File, PathBuf)> {
    create_with(parent, name, site::keep_own(File::options().write(true)))
}

/// Denníky tohto počítača od najnovšieho.
pub fn all(parent: &Path, computer: &str) -> Vec<PathBuf> {
    listed(parent, |name| is_dated(name, PREFIX, computer))
}

impl Diary {
    fn new(place: Place, hidden: Hidden, head: Vec<String>, on: bool) -> Self {
        let mut diary = Self {
            start: *START.get_or_init(Instant::now),
            place,
            hidden,
            startup: Vec::new(),
            head,
            on,
            file: None,
            panics: 0,
            page_errors: 0,
            page_size: 0,
            last: Default::default(),
            found: String::new(),
        };
        if on {
            diary.open();
        }
        diary
    }

    /// Začne súbor. Keď sa nedá, práca pokračuje a denník je iba v pamäti.
    fn open(&mut self) {
        let now = program::local_time(None).unwrap_or_default();
        let name = dated(PREFIX, &self.place.computer, now);
        // Priečinok konta pri prvom spustení ešte nie je.
        let file =
            fs::create_dir_all(&self.place.data).and_then(|()| create(&self.place.data, &name));
        let (file, problem) = match file {
            Ok(file) => (Some(file), None),
            Err(error) => (None, Some(error)),
        };
        self.file = Some(Open {
            text: String::new(),
            file,
            copy: Some(copy(self.place.clone(), name.clone())),
            name,
            full: false,
            waiting: String::new(),
            saving: Arc::default(),
            again: false,
        });
        let [year, month, day, hour, minute, second] = now;
        let begun = format!("Začiatok: {day}. {month}. {year} {hour}:{minute:02}:{second:02}");
        let mut clock =
            "Číslo na začiatku riadka je čas od štartu programu v milisekundách".to_owned();
        // Podľa neho sa denník spojí s Dohľadom, aj keď sa hodiny počítača medzitým posunú.
        if let Some(uptime) = site::uptime() {
            let own = self.start.elapsed().as_millis() as u64;
            clock.push_str(&format!(
                "; program sa spustil {} ms po štarte Windows",
                uptime.saturating_sub(own)
            ));
        }
        clock.push('.');
        for line in self
            .head
            .clone()
            .iter()
            .chain([&begun, &clock, &String::new()])
        {
            self.append(line, false);
        }
        if let Some(error) = problem {
            self.trouble("denník sa v profile konta nedá zapísať", &error.to_string());
        }
    }

    fn append(&mut self, line: &str, vital: bool) {
        let Some(open) = &mut self.file else {
            return;
        };
        let line = format!("{}\r\n", line.trim_end());
        open.text.push_str(&line);
        open.waiting.push_str(&line);
        open.write_waiting();
        if let Some(copy) = &open.copy {
            copy.send(line, vital);
        }
        if vital {
            open.save();
        }
    }

    /// Zapíše riadok s časom. `vital` je pád a koniec: majú miesto aj v plnom denníku.
    fn write(&mut self, text: &str, vital: bool) {
        let (_, repeated) = std::mem::take(&mut self.last);
        if repeated > 0 {
            self.write(&format!("človek: to isté ešte {repeated}×"), false);
        }
        let time = self.start.elapsed().as_millis();
        let Some(open) = &mut self.file else {
            return;
        };
        let line = format!("{time:>8}  {text}");
        let room = if vital { LIMIT } else { LIMIT - RESERVE };
        if open.text.len() + line.len() + 2 > room {
            if !std::mem::replace(&mut open.full, true) {
                let full = "Denník je plný, ďalej je v ňom iba pád alebo koniec.";
                self.append(&format!("{time:>8}  {full}"), true);
            }
        } else {
            self.append(&line, vital);
        }
    }

    /// Slová programu.
    fn note(&mut self, text: &str) {
        if self.on {
            self.write(text, false);
        }
    }

    fn clean(&self, text: &str) -> String {
        // Najprv čistenie, skrátením by z mena ostal nespoznaný kus.
        let hidden = with_typed(&self.hidden);
        cut(&hidden.clean(&cut(text, 4 * MAX_TEXT)), MAX_TEXT)
    }

    /// Označenie, ktoré môže pochádzať od stránky: iba znaky, aké označenia majú. Z programu po štarte
    /// ostane celý názov, iba keď ho program naozaj našiel; inak by ním stránka zapísala čokoľvek.
    fn token(&self, id: &str) -> String {
        if let Some(item) = Item::parse(id) {
            let place = id.split(':').next().unwrap_or_default();
            return if self.startup.contains(&item) {
                self.clean(id)
            } else {
                format!("{place}:?")
            };
        }
        let known = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
        let id = cut(id, 64);
        if !id.is_empty() && id.chars().all(known) {
            id
        } else {
            "?".to_owned()
        }
    }

    fn trouble(&mut self, what: &str, error: &str) {
        let line = format!("{TROUBLE} {what}: {}", self.clean(error));
        self.note(&line);
    }

    /// Zapíše pád. Aj vypnutý denník preň začne súbor.
    fn panic(&mut self, text: &str) {
        self.panics += 1;
        if self.panics <= MAX_PANICS {
            let line = format!("{PANIC} {}", self.clean(text));
            self.demand(&line);
        }
    }

    fn demand(&mut self, line: &str) {
        if self.file.is_none() {
            self.open();
            self.write(
                "Podrobný denník je vypnutý, toto je iba údaj o chybe.",
                true,
            );
        }
        self.write(line, true);
        // Program sa po páde môže hneď skončiť.
        if let Some(open) = &mut self.file {
            open.settle(SETTLE);
        }
    }

    fn end(&mut self) {
        if self.file.is_none() {
            return;
        }
        self.write(END, true);
        let Some(mut open) = self.file.take() else {
            return;
        };
        open.settle(PATIENCE);
        if let Some(copy) = open.copy.take() {
            copy.finish(PATIENCE);
        }
    }

    fn switch(&mut self, on: bool) {
        if self.on == on {
            return;
        }
        if on {
            self.end();
            self.on = true;
            self.open();
            self.write("Podrobný denník sa začína nanovo.", false);
        } else {
            self.note("Podrobný denník sa vypol.");
            self.end();
            self.on = false;
        }
    }

    /// Čo človek urobil. Text aj označenia pochádzajú od stránky.
    fn activity(&mut self, Activity { what, id, text }: &Activity) {
        if !self.on {
            return;
        }
        if *what == What::Problem {
            self.page_errors += 1;
            if self.page_errors < MAX_PAGE_ERRORS {
                self.trouble("stránky", &cut(text, MAX_PAGE_TEXT));
            } else if self.page_errors == MAX_PAGE_ERRORS {
                self.trouble("stránky", "je ich priveľa, ďalšie sa nezapíšu");
            }
            return;
        }
        let id = self.token(id);
        let text = cut(&self.clean(&cut(text, MAX_LABEL)), MAX_LABEL);
        let line = match what {
            What::Press => format!("človek: stlačil „{text}“ [{id}]"),
            What::Check => format!("človek: zaškrtol {id}"),
            What::Uncheck => format!("človek: odškrtol {id}"),
            What::Open => format!("človek: otvoril voľbu {id}"),
            What::Typed => format!("človek: písal do poľa {id}"),
            What::Choose => format!("človek: vybral „{text}“ [{id}]"),
            What::Screen => format!("okno: obrazovka {id}"),
            What::Look => format!("okno: vzhľad {id}"),
            What::Problem => return,
        };
        if self.last.0 == line {
            self.last.1 += 1;
            return;
        }
        // Stránka nesmie minúť miesto, ktoré patrí programu.
        self.page_size += line.len();
        if self.page_size <= LIMIT / 2 {
            self.write(&line, false);
            self.last = (line, 0);
        }
    }

    /// Výsledok zisťovania: najprv to, čo sa zistiť nedalo, aj s dôvodom.
    fn findings(&mut self, findings: &[Finding]) {
        if !self.on {
            return;
        }
        let mut lines = Vec::new();
        for row in findings.iter().filter(|row| row.kind == Kind::Unknown) {
            let reason = self.clean(row.reason.as_deref().unwrap_or("bez dôvodu"));
            lines.push(format!("nedá sa zistiť {}: {reason}", self.token(&row.id)));
        }
        let mut labels: Vec<&str> = findings.iter().map(|row| row.label).collect();
        labels.sort_unstable();
        labels.dedup();
        for label in labels {
            let same = findings.iter().filter(|row| row.label == label);
            let ids: Vec<String> = same.map(|row| self.token(&row.id)).collect();
            lines.push(format!("{label} ({}): {}", ids.len(), ids.join(", ")));
        }
        let found = lines.join("\n");
        if found == self.found {
            return self.note(&format!(
                "zistené ({}): rovnako ako naposledy",
                findings.len()
            ));
        }
        for line in lines {
            self.note(&format!("    {}", cut(&line, MAX_TEXT)));
        }
        self.found = found;
    }
}

/// Kým hodnota žije, v denníku sa nahradia aj tieto texty z polí, v chybe aj v páde.
#[must_use]
pub struct Typing(Vec<String>);

impl Typing {
    pub fn new(texts: &[String]) -> Self {
        // Jediné písmeno by zmizlo aj z vety programu.
        let texts = texts.iter().filter(|text| text.chars().count() > 1);
        let texts: Vec<String> = texts.cloned().collect();
        open(&TYPED).extend(texts.iter().cloned());
        Self(texts)
    }
}

impl Drop for Typing {
    fn drop(&mut self) {
        let mut all = open(&TYPED);
        for text in &self.0 {
            // Ten istý text môže mať súčasne aj iný príkaz.
            if let Some(index) = all.iter().position(|own| own == text) {
                all.swap_remove(index);
            }
        }
    }
}

/// Doplní texty z polí, s ktorými sa práve pracuje.
fn with_typed(hidden: &Hidden) -> Hidden {
    let mut hidden = hidden.clone();
    for text in open(&TYPED).iter() {
        hidden.add(text.clone(), "<text z poľa>");
    }
    hidden
}

/// Čo stránka hlási.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    what: What,
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
}

/// Druh hlásenia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum What {
    Press,
    Check,
    Uncheck,
    Open,
    Typed,
    Choose,
    Screen,
    Look,
    /// Chyba v kóde stránky.
    Problem,
}

fn with(act: impl FnOnce(&mut Diary)) {
    if let Some(diary) = &mut *open(&DIARY) {
        act(diary);
    }
}

/// Slová programu, nič z počítača v nich nesmie byť.
pub fn note(text: &str) {
    with(|diary| diary.note(text));
}

/// Slová programu a za nimi text, v ktorom môže byť čokoľvek.
pub fn foreign(own: &str, text: &str) {
    with(|diary| {
        let line = format!("{own}{}", diary.clean(text));
        diary.note(&line);
    });
}

/// Chyba: čo sa nepodarilo a prečo.
pub fn trouble(what: &str, error: &str) {
    with(|diary| diary.trouble(what, error));
}

/// Čo hlási stránka.
pub fn activity(activity: &Activity) {
    with(|diary| diary.activity(activity));
}

/// Hlásenia skrytej časti. Majú ostať aj po výpadku prúdu.
pub fn helper(text: &str) {
    with(|diary| {
        if diary.on {
            diary.write(&format!("skrytá časť: {text}"), true);
        }
    });
    // Kódom 101 sa končí program v Ruste, ktorý spadol. Prečo, nechal v registri.
    if text.ends_with(" 101")
        && let [_, Some(reason)] = site::last_texts()
    {
        trouble("skrytej časti", &reason);
    }
}

/// S ktorými voľbami príkaz pracuje.
pub fn selection(choices: &[Choice]) {
    with(|diary| {
        let ids = choices.iter().map(|choice| diary.token(&choice.id));
        let ids: Vec<String> = ids.collect();
        let list = cut(&ids.join(", "), MAX_TEXT);
        diary.note(&format!("    voľby ({}): {list}", ids.len()));
    });
}

/// Výsledok zisťovania.
pub fn findings(findings: &[Finding]) {
    with(|diary| diary.findings(findings));
}

/// Ktoré programy po štarte program našiel.
pub fn startup(found: &Found) {
    with(|diary| diary.startup = items(found));
}

fn items(found: &Found) -> Vec<Item> {
    let programs = found.programs.iter();
    programs.map(|program| program.item.clone()).collect()
}

/// Kroky behu, ako ich hlási oknu.
pub fn progress(message: &Progress) {
    with(|diary| {
        let token = |id: &str| diary.token(id);
        let line = match message {
            Progress::Asking => "beh: čaká na povolenie Windows".to_owned(),
            Progress::Confirming => "beh: čaká na potvrdenie programov v okienku".to_owned(),
            Progress::Started { id } => format!("beh: začína sa {}", token(id)),
            Progress::Done { row, done, total } => {
                format!("beh: {done}/{total} {}: {}", token(&row.id), row.label)
            }
            // Stačí začiatok, koniec a štvrtiny.
            Progress::Downloading { id, percent } if percent % 25 == 0 => {
                format!("beh: sťahuje sa {}, {percent} %", token(id))
            }
            Progress::Downloading { .. } => return,
            Progress::Stay => "okno sa pokúsil niekto zavrieť počas práce".to_owned(),
        };
        diary.note(&line);
    });
}

/// Ako beh dopadol a kde je jeho záznam. Dôvody sú v ňom.
pub fn finished(summary: &Summary) {
    note(&format!("beh: {}", summary.title));
    let name = summary.file.as_ref().and_then(|file| file.file_name());
    if let Some(name) = name {
        foreign("beh: podrobnosti sú v zázname ", &name.to_string_lossy());
    }
    for problem in summary
        .lines
        .iter()
        .filter(|line| line.starts_with("Pozor"))
    {
        trouble("behu", problem);
    }
}

/// Vykoná príkaz stránky a zapíše jeho trvanie a výsledok. Vlastnú chybu programu zmení na chybu
/// príkazu, stránka by inak čakala navždy. `typed` sú texty z polí, v chybe
/// aj v páde sa nahradia.
pub fn command<T>(
    name: &str,
    typed: &[String],
    act: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let start = Instant::now();
    let _typing = Typing::new(typed);
    note(&format!("{name}: začiatok"));
    let result = catch_unwind(AssertUnwindSafe(act)).unwrap_or_else(|_| Err(CRASHED.to_owned()));
    let took = start.elapsed().as_millis();
    match &result {
        Ok(_) => note(&format!("{name}: v poriadku, {took} ms")),
        Err(error) => trouble(&format!("{name} po {took} ms"), error),
    }
    result
}

/// Začne denník tohto spustenia. Či má byť zapnutý, určí profil `profile` vedľa programu, inak konto.
/// Vráti, čo povedať o minulom spustení, ak sa neskončilo normálne.
pub fn begin(
    host: &Host<'_>,
    what: &str,
    site: &site::Site,
    profile: &str,
) -> Option<&'static str> {
    let data = host.data.clone()?;
    let from_profile = profiles::read(host, profiles::Shelf::Program, profile, host.words.catalog);
    let from_profile = from_profile.ok().flatten();
    let from_profile = from_profile.and_then(|loaded| loaded.profile.diary);
    let on = from_profile.unwrap_or_else(|| is_wanted(&data));
    let previous = previous(&data, &host.computer);
    let mut hidden = host.hidden.clone();
    hidden.add(safe(&host.computer), "<počítač>");
    let mut head = vec![title("denník", what)];
    head.extend(site.lines().map(|line| hidden.clean(&line)));
    let place = Place {
        data,
        beside: host.beside.clone(),
        computer: host.computer.clone(),
    };
    let mut diary = Diary::new(place, hidden, head, on);
    diary.startup = items(&host.startup);
    diary.note("program je pripravený");
    let offer = match previous {
        Previous::Fine => None,
        Previous::Off => {
            diary.note("minulé spustenie nemá koniec, počítač sa však medzitým vypol");
            None
        }
        Previous::Broken => {
            diary.note("minulé spustenie sa neskončilo normálne");
            Some(
                "Minulé spustenie ZORY sa neskončilo normálne. Ak nevieš prečo, vytvor správu pre \
                 vývojára.",
            )
        }
    };
    *open(&DIARY) = Some(diary);
    offer
}

/// Prvý riadok denníka aj správy.
pub fn title(kind: &str, what: &str) -> String {
    let commit = match zora_core::stamp::commit() {
        "" => "neuvedený",
        commit => commit,
    };
    let version = env!("CARGO_PKG_VERSION");
    format!("ZORA {version}, commit {commit} – {kind}, {what}")
}

/// Ako sa skončilo minulé spustenie.
#[derive(Debug, PartialEq, Eq)]
enum Previous {
    Fine,
    /// Koniec chýba, ale počítač sa medzitým vypol.
    Off,
    Broken,
}

fn previous(data: &Path, computer: &str) -> Previous {
    let Some(last) = all(data, computer).into_iter().next() else {
        return Previous::Fine;
    };
    // Píše ho iné okno, ktoré ešte beží. O spustení pred ním už povedalo samo.
    if site::is_written(&last) {
        return Previous::Fine;
    }
    // Keď sa prečítať nedá, nič sa netvrdí.
    let Ok(text) = read(&last, 2 * LIMIT) else {
        return Previous::Fine;
    };
    if is_ended(&text) {
        return Previous::Fine;
    }
    let time = fs::metadata(&last).and_then(|about| about.modified());
    let crashed = text.lines().any(|line| is_line(line, PANIC));
    if !crashed && time.is_ok_and(site::restarted_since) {
        Previous::Off
    } else {
        Previous::Broken
    }
}

/// Riadok bez času, ak ho zapísal denník sám.
fn without_time(line: &str) -> Option<&str> {
    let (time, text) = line.trim_start().split_once("  ")?;
    let number = !time.is_empty() && time.bytes().all(|byte| byte.is_ascii_digit());
    number.then_some(text)
}

fn is_line(line: &str, start: &str) -> bool {
    without_time(line).is_some_and(|text| text.starts_with(start))
}

/// Či sa denník skončil normálne.
pub fn is_ended(text: &str) -> bool {
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    last.and_then(without_time) == Some(END)
}

/// Riadky o chybách a pádoch.
pub fn troubles(text: &str) -> impl Iterator<Item = &str> {
    let wanted = |line: &&str| is_line(line, TROUBLE) || is_line(line, PANIC);
    text.lines().filter(wanted)
}

/// Názov a text rozpísaného denníka.
pub fn current() -> Option<(String, String)> {
    let diary = open(&DIARY);
    let open = diary.as_ref()?.file.as_ref()?;
    // Druhý denník v tej istej sekunde má v názve súboru aj poradie.
    let path = open.file.as_ref().and_then(|(_, path)| path.file_stem());
    let name = path.map(|name| name.to_string_lossy().into_owned());
    Some((name.unwrap_or_else(|| open.name.clone()), open.text.clone()))
}

/// Či sa podrobný denník píše.
pub fn is_on() -> bool {
    open(&DIARY).as_ref().is_none_or(|diary| diary.on)
}

/// Zapne alebo vypne denník pre toto spustenie, napríklad podľa načítaného profilu.
pub fn switch(on: bool) {
    with(|diary| diary.switch(on));
}

/// Zapne alebo vypne denník a zapamätá si to pre konto.
pub fn remember(host: &Host<'_>, on: bool) -> Result<(), String> {
    switch(on);
    let data = host.data.as_ref().ok_or("Priečinok konta chýba.")?;
    store(data, on)
        .map_err(|error| format!("Platí to iba teraz, zapamätať sa to nepodarilo: {error}"))
}

/// Či si konto denník nevyplo.
fn is_wanted(data: &Path) -> bool {
    fs::symlink_metadata(data.join(OFF)).is_err()
}

fn store(data: &Path, on: bool) -> io::Result<()> {
    let mark = data.join(OFF);
    // Zapnúť zapnutý ani vypnúť vypnutý nie je chyba.
    let (done, same) = if on {
        (fs::remove_file(mark), io::ErrorKind::NotFound)
    } else {
        fs::create_dir_all(data)?;
        (
            File::create_new(mark).map(drop),
            io::ErrorKind::AlreadyExists,
        )
    };
    match done {
        Err(error) if error.kind() == same => Ok(()),
        result => result,
    }
}

/// Zmaže denníky a súbory Dohľadu tohto počítača na oboch miestach. Zapnutý denník potom začne nový.
pub fn clear(host: &Host<'_>) -> Result<(), String> {
    let mut on = false;
    with(|diary| {
        on = diary.on;
        diary.switch(false);
        diary.end();
    });
    let places = [host.data.as_deref(), host.beside.as_deref()];
    let mut failed = 0;
    for parent in places.into_iter().flatten() {
        for path in all(parent, &host.computer) {
            failed += usize::from(fs::remove_file(path).is_err());
        }
        // Súbor, do ktorého Dohľad práve píše, ostane; zmaže ho ďalšie mazanie.
        let watched = listed(parent, |name| {
            is_dated(name, output::PREFIX, &host.computer)
        });
        for path in watched.into_iter().filter(|path| !site::is_written(path)) {
            failed += usize::from(fs::remove_file(path).is_err());
        }
    }
    if let Some(data) = &host.data {
        Memory::forget(data);
    }
    switch(on);
    if failed == 0 {
        Ok(())
    } else {
        Err(format!(
            "Niektoré denníky sa zmazať nedali ({failed}). Zavri iné okná ZORY a skús to znova."
        ))
    }
}

/// Pred zmenami počítača: čo je v denníku doteraz, má ostať aj po výpadku prúdu. Vlákno behu na to chvíľu
/// počká, ostatné vlákna medzitým do denníka písať môžu.
pub fn settle() {
    let mut saving = None;
    with(|diary| {
        if let Some(open) = &mut diary.file {
            open.save();
            saving = Some(open.saving.clone());
        }
    });
    if let Some(saving) = saving {
        saving.wait(SETTLE);
    }
}

/// Normálny koniec programu.
pub fn end() {
    with(Diary::end);
}

/// Kde je denník, pre človeka.
pub fn place() -> Option<PathBuf> {
    let diary = open(&DIARY);
    let (_, path) = diary.as_ref()?.file.as_ref()?.file.as_ref()?;
    Some(path.clone())
}

/// Chyba, pre ktorú sa okno neotvorilo. Zapíše sa aj do vypnutého denníka.
pub fn window_failed(error: &str) {
    with(|diary| {
        let line = format!("{TROUBLE} okno sa neotvorilo: {}", diary.clean(error));
        diary.demand(&line);
    });
}

/// Okno sa začína kresliť.
pub fn window_lives() {
    WINDOW.store(true, Ordering::Relaxed);
    note("okno: vytvorené");
}

/// Stránka sa ohlásila.
pub fn page_lives() {
    PAGE.store(true, Ordering::Relaxed);
}

/// Prázdne okno by inak nepovedalo nič. Vlákno iba spí.
pub fn watch_page() {
    const LATE: Duration = Duration::from_secs(60);
    std::thread::spawn(|| {
        std::thread::sleep(LATE);
        if !PAGE.load(Ordering::Relaxed) {
            window_failed("stránka sa ani po minúte neohlásila");
            site::tell(&format!(
                "Okno ZORY sa zatiaľ nenačítalo. Ak ostane prázdne, zatvor ho a vytvor správu pre \
                 vývojára: stlač Win + R a napíš cestu k programu a za ňu medzeru a {}.",
                crate::report::SWITCH
            ));
        }
    });
}

/// Odteraz sa každý pád zapíše: do denníka, a kde nie je, teda v časti s právami správcu, do registra.
/// Volá sa ako prvé, nič pritom nenačíta.
pub fn watch_panics() {
    START.get_or_init(Instant::now);
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        crashed(&described(info));
        before(info);
    }));
}

fn crashed(text: &str) {
    let written = match patiently() {
        Some(mut diary) => match &mut *diary {
            Some(diary) => {
                diary.panic(text);
                true
            }
            None => false,
        },
        // Denník drží vlákno, ktoré práve spadlo.
        None => false,
    };
    if !written {
        let hidden = with_typed(&Hidden::new(site::names()));
        site::save_last_error(&hidden.clean(text));
    }
    let main = std::thread::current().name() == Some("main");
    if main && WINDOW.load(Ordering::Relaxed) {
        let place = place().map_or_else(String::new, |place| {
            format!(" Čo sa stalo, je v súbore\n{}", place.display())
        });
        site::tell(&format!(
            "ZORA sa nečakane ukončila.{place}\n\nSpusti ju znova a ponúkne ti vytvoriť správu pre \
             vývojára."
        ));
    }
}

/// Denník do sekundy, alebo nič. Pád mohol prísť, práve keď ho to isté vlákno držalo.
fn patiently() -> Option<MutexGuard<'static, Option<Diary>>> {
    for _ in 0..100 {
        match DIARY.try_lock() {
            Ok(diary) => return Some(diary),
            Err(TryLockError::Poisoned(diary)) => return Some(diary.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    None
}

/// Miesto v kóde a text pádu.
pub fn described(info: &PanicHookInfo<'_>) -> String {
    let mut text = String::new();
    if let Some(place) = info.location() {
        let _ = write!(text, "{}:{}: ", short(place.file()), place.line());
    }
    text + info.payload_as_str().unwrap_or("bez textu")
}

/// Súbor kódu bez priečinkov toho, kto program zostavil: od názvu knižnice po súbor.
fn short(file: &str) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let source = parts.iter().rposition(|part| *part == "src");
    let start = source.map_or(parts.len() - 1, |source| source.saturating_sub(1));
    parts[start..].join("/")
}

// Skúšky zakladajú odkazy tak, ako to vie iba Unix.
#[cfg(all(test, unix))]
#[path = "tests/diary.rs"]
mod tests;
