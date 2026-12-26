//! Pred a po: čo sa na počítači po behu naozaj zmenilo, v číslach, ktorým sa dá veriť.
//!
//! Porovnáva sa iba to, čo sa dá zistiť presne a rýchlo. Čo závisí od toho, ktoré programy má človek
//! práve otvorené (procesy, pamäť, procesor), sem nepatrí: po reštarte by vždy vyšlo lepšie a ZORA by
//! sľubovala, čo nespravila. O rýchlosti preto nehovorí nič.

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::computer::GB;
use crate::record::replace;

/// Súbor v priečinku ZORY v profile konta. Príponu nemá, `.json` sú tam záznamy, podľa ktorých sa dá
/// niečo vrátiť.
pub const FILE: &str = "pred-a-po";
const FORMAT: u32 = 1;
/// Najväčší súbor; skutočný má necelý kilobajt.
const MAX_FILE: u64 = 8 * 1024;
/// Väčšie počty a disky nie sú, taký súbor nenapísala ZORA.
const MAX_COUNT: u32 = 100_000;
const MAX_BYTES: u64 = 1 << 60;

/// Desatina GB, na toľko sa miesto ukazuje.
const TENTH: u64 = GB / 10;
/// Pol GB si Windows bežne vezme alebo uvoľní aj sám, napríklad na dočasné súbory.
const DISK_NOISE: u64 = 5;
/// Služby si Windows zapína a vypína podľa potreby.
const SERVICE_NOISE: u32 = 10;
/// Po štarte sa služby ešte chvíľu rozbiehajú, dovtedy sa ich počet neporovnáva.
const SETTLED: u64 = 10 * 60 * 1000;

const NOT_MEASURABLE: &str = "bez merateľnej zmeny";
/// Názov časti v okne, v zázname aj v správe.
pub const TITLE: &str = "Pred a po";

/// Kedy sa meralo. Hodiny počítača môže niekto posunúť, preto k nim patrí aj čas od štartu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moment {
    /// Milisekundy od roku 1970.
    pub time: u64,
    /// Koľko milisekúnd Windows beží bez reštartu.
    pub uptime: u64,
}

impl Moment {
    /// Či sa počítač medzi týmito chvíľami reštartoval. Pozná sa podľa času od štartu: buď počítač beží
    /// kratšie než predtým, alebo jeho odhadovaný štart (čas mínus beh) padol až za prvé meranie. Druhá
    /// časť zachytí aj reštart, po ktorom počítač beží dlhšie než pri prvom meraní (napríklad meranie
    /// 12 minút po štarte, reštart, otvorenie po hodine). Známa drobnosť: posun hodín dopredu o viac, než
    /// ako dlho počítač beží, vyzerá rovnako; porovnanie pred a po tým môže zbytočne označiť reštart,
    /// nič však nepokazí, len sa stav po behu zmeria znova.
    fn restarted(self, now: Self) -> bool {
        now.uptime < self.uptime || now.time.saturating_sub(now.uptime) > self.time
    }

    fn is_settled(self) -> bool {
        self.uptime >= SETTLED
    }
}

/// Odtlačok stavu. `None` znamená, že sa to zistiť nedalo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// Kedy vznikol.
    pub at: Moment,
    /// Voľné miesto na disku s Windows v bajtoch.
    pub free: Option<u64>,
    /// Koľko programov sa spúšťa po prihlásení, bez ochrany počítača.
    pub startup: Option<u32>,
    /// Koľko aplikácií z upratovania konto má.
    pub apps: Option<u32>,
    /// Koľko služieb beží.
    pub services: Option<u32>,
}

impl Snapshot {
    fn is_plausible(&self) -> bool {
        let counts = [self.startup, self.apps, self.services];
        self.free.is_none_or(|free| free <= MAX_BYTES)
            && counts.into_iter().flatten().all(|n| n <= MAX_COUNT)
    }
}

/// Stav pred behom a po ňom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    /// Tesne pred behom.
    pub before: Snapshot,
    /// Po behu, neskôr po reštarte. Chýba, kým beh nedobehol.
    pub after: Option<Snapshot>,
    /// Kedy sa naposledy niečo menilo; od tejto chvíle sa čaká na reštart.
    changed: Moment,
    /// Koľko programov beh nainštaloval.
    pub programs: u32,
    /// Či beh dobehol do konca.
    finished: bool,
    /// Či sa zmeny medzitým vracali.
    undone: bool,
}

impl Comparison {
    fn new(before: Snapshot) -> Self {
        Self {
            before,
            after: None,
            changed: before.at,
            programs: 0,
            finished: false,
            undone: false,
        }
    }

    /// Beh dobehol, toto je stav hneď po ňom.
    pub fn finish(&mut self, after: Snapshot) {
        (self.after, self.changed, self.finished) = (Some(after), after.at, true);
    }

    /// Zmeny sa idú vracať. Porovnanie ostane, ale stav po behu už neplatí.
    pub fn undo(&mut self) {
        (self.after, self.undone, self.finished) = (None, true, false);
    }

    /// Či je stav po behu zmeraný až po reštarte.
    pub fn is_after_restart(&self) -> bool {
        (self.after).is_some_and(|after| self.changed.restarted(after.at))
    }

    /// Či treba stav po behu zmerať teraz: po reštarte, a keď vtedy počítač bežal iba chvíľu, ešte raz.
    /// Tiež po behu, ktorý niečo prerušilo. Inak sa hotový výsledok nemení.
    pub fn is_due(&self, now: Moment) -> bool {
        match self.after {
            None => true,
            Some(after) if self.is_after_restart() => !after.at.is_settled() && now.is_settled(),
            Some(_) => self.changed.restarted(now),
        }
    }

    /// Stav po reštarte alebo po prerušenom behu.
    pub fn remeasure(&mut self, after: Snapshot) {
        self.after = Some(after);
    }

    /// Riadky porovnania. Čo sa zistiť nedalo alebo sa poctivo porovnať nedá, v nich nie je.
    pub fn rows(&self) -> Vec<Row> {
        self.rows_since(&self.before)
    }

    /// Riadky voči skoršiemu stavu.
    pub fn rows_since(&self, before: &Snapshot) -> Vec<Row> {
        let Some(after) = &self.after else {
            return Vec::new();
        };
        let disk = before.free.zip(after.free);
        let startup = before.startup.zip(after.startup);
        let apps = before.apps.zip(after.apps).filter(|(a, b)| a != b);
        let services = before.services.zip(after.services);
        let services = services.filter(|_| services_problem(before, self).is_none());
        let rows = [
            disk.map(|(a, b)| disk_row(a, b, self.programs)),
            startup.map(|(a, b)| startup_row(a, b, self.is_after_restart())),
            apps.map(|(a, b)| apps_row(a, b)),
            services.map(|(a, b)| services_row(a, b)),
        ];
        rows.into_iter().flatten().collect()
    }

    /// Čo treba k číslam vedieť.
    pub fn notes(&self) -> Vec<&'static str> {
        let state = match (self.undone, self.finished) {
            (true, _) => Some("Zmeny sa medzitým vracali, „Po“ je stav po vrátení."),
            (false, false) => {
                Some("Práca sa vtedy nedokončila, zmeniť sa mohla iba časť vybraných volieb.")
            }
            (false, true) => None,
        };
        let services = services_problem(&self.before, self);
        let speed = "Rýchlosť ZORA nemeria, preto o nej nič nesľubuje.";
        state.into_iter().chain(services).chain([speed]).collect()
    }
}

/// Prečo sa služby zatiaľ alebo vôbec porovnať nedajú.
fn services_problem(before: &Snapshot, comparison: &Comparison) -> Option<&'static str> {
    let after = comparison.after?;
    if before.services.is_none() || after.services.is_none() {
        Some("Počet spustených služieb sa zistiť nedá.")
    } else if !before.at.is_settled() {
        Some("Služby sa porovnať nedajú: pred zmenou bol počítač zapnutý iba chvíľu.")
    } else if !comparison.is_after_restart() {
        // Hneď po behu bežia aj tie, ktoré Windows spustil iba kvôli nemu.
        Some(
            "Spustené služby sa dajú poctivo porovnať až po reštarte počítača. Keď potom ZORU \
             otvoríš, porovnanie doplní.",
        )
    } else if !after.at.is_settled() {
        Some(
            "Počítač bol zapnutý iba chvíľu. Služby ZORA porovná, keď ju otvoríš aspoň 10 minút po \
             štarte.",
        )
    } else {
        None
    }
}

/// Jeden riadok pre človeka.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// Čo sa porovnáva.
    pub name: &'static str,
    /// Hodnota pred behom.
    pub before: String,
    /// Hodnota po behu.
    pub after: String,
    /// Rozdiel slovami.
    pub difference: String,
    /// Čo to znamená.
    pub meaning: &'static str,
}

impl Row {
    /// Riadok do záznamu a správy.
    pub fn line(&self) -> String {
        let Self {
            name,
            before,
            after,
            difference,
            ..
        } = self;
        format!("{name}: {before} → {after} ({difference})")
    }
}

/// O koľko je to viac alebo menej.
fn change(before: u32, after: u32) -> String {
    match after.cmp(&before) {
        Ordering::Equal => "bez zmeny".to_owned(),
        Ordering::Less => format!("o {} menej", before - after),
        Ordering::Greater => format!("o {} viac", after - before),
    }
}

fn disk_row(before: u64, after: u64, programs: u32) -> Row {
    let (before, after) = (before / TENTH, after / TENTH);
    let gigabytes = |tenths: u64| format!("{},{} GB", tenths / 10, tenths % 10);
    let by = before.abs_diff(after);
    let (difference, meaning) = if by < DISK_NOISE {
        let meaning = if programs > 0 {
            "Pridané programy zabrali menej, než o koľko sa miesto mení aj samo."
        } else {
            "Rozdiel do pol GB robí Windows aj sám."
        };
        (NOT_MEASURABLE.to_owned(), meaning)
    } else if after > before {
        let meaning =
            "Miesta pribudlo. Uvoľňuje ho aj Windows, nemusí to byť iba týmto nastavením.";
        (format!("o {} viac", gigabytes(by)), meaning)
    } else {
        let meaning = if programs > 0 {
            "Miesta ubudlo, zabrali ho pridané programy. Časť si mohol vziať aj Windows."
        } else {
            "Miesta ubudlo. Berie si ho aj Windows, napríklad na aktualizácie a body obnovenia."
        };
        (format!("o {} menej", gigabytes(by)), meaning)
    };
    Row {
        name: "Voľné miesto na disku s Windows",
        before: gigabytes(before),
        after: gigabytes(after),
        difference,
        meaning,
    }
}

fn startup_row(before: u32, after: u32, restarted: bool) -> Row {
    Row {
        name: "Programy po štarte",
        before: before.to_string(),
        after: after.to_string(),
        difference: change(before, after),
        meaning: match after.cmp(&before) {
            Ordering::Less if restarted => "Po prihlásení sa ich samo spúšťa menej.",
            Ordering::Less => "Od ďalšieho prihlásenia sa ich samo spustí menej.",
            Ordering::Equal => "Po prihlásení sa ich samo spúšťa rovnako veľa.",
            Ordering::Greater => {
                "Po prihlásení sa ich samo spúšťa viac, pridáva ich napríklad nový program."
            }
        },
    }
}

fn apps_row(before: u32, after: u32) -> Row {
    Row {
        name: "Aplikácie z upratovania",
        before: before.to_string(),
        after: after.to_string(),
        difference: change(before, after),
        meaning: if after < before {
            "V tvojom konte ich je menej. Miesto na disku sa tým spravidla neuvoľní."
        } else {
            "V tvojom konte ich je viac."
        },
    }
}

fn services_row(before: u32, after: u32) -> Row {
    let (difference, meaning) = if before.abs_diff(after) < SERVICE_NOISE {
        (
            NOT_MEASURABLE.to_owned(),
            "Windows ich zapína a vypína podľa potreby, toľko kolíše ich počet aj sám.",
        )
    } else if after < before {
        (
            change(before, after),
            "Na pozadí ich beží menej. Na rýchlosti to cítiť byť nemusí.",
        )
    } else {
        (
            change(before, after),
            "Na pozadí ich beží viac, napríklad pre nový program alebo aktualizáciu.",
        )
    };
    Row {
        name: "Spustené služby",
        before: before.to_string(),
        after: after.to_string(),
        difference,
        meaning,
    }
}

/// Čo je v súbore: posledné porovnanie a stav pred skorším behom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    format: u32,
    /// Posledné porovnanie.
    pub last: Comparison,
    /// Stav pred behom, ktorý bol pred posledným.
    pub earlier: Option<Snapshot>,
}

impl Stored {
    /// Začne porovnanie nového behu. Z predošlého ostane iba jeho východisko.
    pub fn begin(before: Snapshot, previous: Option<&Self>) -> Self {
        Self {
            format: FORMAT,
            last: Comparison::new(before),
            earlier: previous.map(|previous| previous.last.before),
        }
    }

    /// Prečíta súbor konta. Poškodený, cudzí, priveľký alebo z inej verzie sa ignoruje: je to iba
    /// informácia, nič sa podľa neho nemení.
    pub fn read(data: &Path) -> Option<Self> {
        let mut text = String::new();
        let file = File::open(data.join(FILE)).ok()?;
        file.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
        if text.len() as u64 > MAX_FILE {
            return None;
        }
        let stored: Self = serde_json::from_str(&text).ok()?;
        let snapshots = [Some(stored.last.before), stored.last.after, stored.earlier];
        let plausible = snapshots.iter().flatten().all(Snapshot::is_plausible);
        (stored.format == FORMAT && plausible).then_some(stored)
    }

    /// Zapíše súbor konta, s `None` ho zmaže.
    pub fn write(data: &Path, stored: Option<&Self>) -> Result<(), String> {
        let path = data.join(FILE);
        let done = match stored {
            Some(stored) => serde_json::to_string_pretty(stored)
                .map_err(Into::into)
                .and_then(|text| replace(&path, &(text + "\n"))),
            None => match fs::remove_file(&path) {
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                done => done,
            },
        };
        done.map_err(|error| error.to_string())
    }
}
