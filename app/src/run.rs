//! Jeden beh z okna: nastavenie alebo vrátenie s priebehom, súhrnom a záznamom pre človeka.
//!
//! O tom, čo sa smie zmeniť, rozhoduje [`Session`]; tu sa jej výsledky iba menia na text.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::Serialize;
use zora_core::apps::App;
use zora_core::browsers::{secrets, typed_state};
use zora_core::catalog::{Restart, Scope, Setting};
use zora_core::computer::Computer;
use zora_core::describe::{Private, Words, count, takes_effect};
use zora_core::drive::{Connection, Login};
use zora_core::names::{Name, Named, current, is_active};
use zora_core::programs::Program;
use zora_core::startup::{Found, Item, find};
use zora_core::state::{Place, State};
use zora_core::system::Reading;
use zora_helper::Session;
use zora_helper::protocol::{ProgramResult, Reply, SetReport, SetResult, UndoResult};
use zora_helper::supply::{Downloads, Shop, Step};

use crate::apps::{self, Cleanup};
use crate::comparison::{Meter, Tracker, View};
use crate::log::{self, Hidden, Log, Saved, file_name, forget_old, safe, unchanged_name};
use crate::programs;
use crate::view::{Finding, Kind, preview, set_finding, spare_point, undo_findings};

/// Prázdny súbor v priečinku konta: beh čaká na reštart od chvíle, keď vznikol. Dovtedy ZORA nezisťuje
/// novú verziu ([`crate::updates`]).
pub const WAITS: &str = "caka-na-restart";
const RESTART: &str = "Treba reštart";

/// Čo beh potrebuje od počítača okrem [`Session`].
#[derive(Clone)]
pub struct Host<'a> {
    /// Kde sa hľadajú slová pre človeka.
    pub words: Words<'a>,
    /// Programy: zoznam, čo je nainštalované a odkiaľ sa berú súbory.
    pub shop: Shop<'a>,
    /// Aplikácie, ktoré vie ZORA kontu odobrať a vrátiť.
    pub cleanup: Cleanup<'a>,
    /// Programy po štarte; ich voľby sú na konci katalógu v `words`.
    pub startup: Found,
    /// Priečinok ZORY v profile konta. `None` pri behu bez otázok s právami správcu: ten nezapisuje
    /// ani sem, ani vedľa programu.
    pub data: Option<PathBuf>,
    /// Priečinok s programom.
    pub beside: Option<PathBuf>,
    /// Meno počítača; patrí iba do názvu súboru.
    pub computer: String,
    /// Čo sa do záznamu nesmie dostať; názvy z voľby pridá beh sám.
    pub hidden: Hidden,
    /// Dnešný miestny čas.
    pub now: [u16; 6],
    /// Zistí prehľad počítača, ktorým sa záznam začína.
    pub about: fn() -> Computer,
    /// Zmeria stav pred behom a po ňom.
    pub meter: Meter,
    /// Riadky na začiatok záznamu.
    pub intro: Vec<String>,
    /// Čo sa z výberu vynechalo ešte pred behom. Beh potom nie je celý.
    pub problems: Vec<String>,
    /// Beh bez otázok: záznam behu, ktorý nič nezmenil, nahradí predošlý taký.
    pub unattended: bool,
}

/// Správa o priebehu pre okno.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Progress {
    /// Sťahuje sa program; stiahnutých je toľkoto percent.
    Downloading { id: String, percent: u32 },
    /// Windows sa práve pýta na povolenie.
    Asking,
    /// Okienko skrytej časti sa pýta na zoznam programov.
    Confirming,
    /// Začala sa voľba s týmto označením.
    Started { id: String },
    /// Voľba alebo jej časť je hotová.
    Done {
        row: Box<Finding>,
        done: usize,
        total: usize,
    },
    /// Okno sa pokúsil niekto zavrieť.
    Stay,
}

/// Ako beh dopadol.
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub title: &'static str,
    pub lines: Vec<String>,
    pub rows: Vec<Finding>,
    /// Čo ešte treba, aby platilo všetko; `None` znamená, že nič. Reštart postačí vždy.
    pub restart: Option<&'static str>,
    /// Označenia volieb, ktoré má zmysel skúsiť znova.
    pub retry: Vec<String>,
    /// Čo povedať človeku, než uzavrie beh, z ktorého sa niečo vrátiť nepodarilo. Inak prázdne.
    pub close: Vec<&'static str>,
    /// Stav pred behom a po ňom, ak sa niečo zmenilo.
    pub comparison: Option<View>,
    /// Čo sa stalo so záznamom, pre človeka.
    pub log: Vec<String>,
    /// Záznam, ktorý vie okno ukázať v Prieskumníkovi.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

/// Čo by sa vrátilo.
#[derive(Debug, Serialize)]
pub struct UndoPlan {
    pub lines: Vec<String>,
    pub rows: Vec<Finding>,
    /// Názov tlačidla na potvrdenie; `None` znamená, že niet čo vrátiť.
    pub confirm: Option<&'static str>,
}

/// Čo beh robí.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    Set,
    Undo,
    Uninstall,
    /// Vrátenie aplikácií.
    Restore,
}

/// Rozpracovaný beh.
struct Run<'a> {
    words: Words<'a>,
    hidden: Hidden,
    task: Task,
    /// Či sa beh uzavrie, aj keď sa niečo vrátiť nepodarí.
    close: bool,
    /// Či sa iba ukazuje, čo by sa zmenilo.
    shown: bool,
    log: Log,
    host: &'a Host<'a>,
    send: &'a dyn Fn(Progress),
    /// Prehľad počítača zo začiatku záznamu.
    about: Option<Computer>,
    /// Porovnanie stavu pred behom a po ňom.
    tracker: Option<Tracker>,
    rows: Vec<Finding>,
    undone: Vec<UndoResult>,
    done: usize,
    total: usize,
    /// Kedy sa začal celý beh a kedy posledná voľba.
    start: Instant,
    began: Option<Instant>,
}

/// Nastaví voľby, nainštaluje programy a odoberie aplikácie. Chybu vráti iba vtedy, keď sa beh vôbec
/// nezačal. `stop` zastaví sťahovanie programov, na ostatnú prácu vplyv nemá.
pub fn set(
    session: Session<'_>,
    settings: &[&Setting],
    programs: &[&Program],
    apps: &[&App],
    host: &Host<'_>,
    stop: &AtomicBool,
    send: &dyn Fn(Progress),
) -> Result<Summary, String> {
    let _lock = lock(host)?;
    let total = settings.len() + programs.len() + apps.len();
    let what = format!("nastavenie vybraných volieb ({total})");
    let hidden = hidden(host, typed(settings));
    let mut run = Run::start(host, hidden, send, &what, total, Task::Set);
    run.tracker = Some(Tracker::set(host, run.about.as_ref()));
    let run = RefCell::new(run);
    let mut session = ask_aloud(session, &run);
    let result = catch_unwind(AssertUnwindSafe(|| {
        // Bez priečinka konta nie je kam zapísať, čo treba vrátiť, preto sa neodoberie nič.
        // Najprv aplikácie: zákaz behu na pozadí sa potom tej odobratej už netýka.
        if let Some(data) = &host.data {
            for app in apps {
                run.borrow_mut().note(&Reply::Started(app.id.clone()));
                let row = apps::remove(app, &host.cleanup, data);
                run.borrow_mut().add(row);
            }
        }
        // Priečinok konta chýba iba pri behu bez otázok a ten programy neinštaluje.
        let downloads = host.data.as_deref().map(Downloads::new);
        let mut supply = |note: &mut dyn FnMut(&Reply)| match &downloads {
            Some(downloads) => prepare(host, programs, downloads, stop, &run, note),
            None => Vec::new(),
        };
        session.set(settings, &mut supply, &mut |reply| {
            run.borrow_mut().note(reply);
        });
    }));
    drop(session);
    let mut run = run.into_inner();
    let mut problems = host.problems.clone();
    if let Err(payload) = result {
        problems.push(interrupted(&*payload));
        for setting in settings {
            if run.rows.iter().all(|row| row.id != setting.id) {
                run.note(&Reply::Set(SetResult {
                    setting: setting.id.clone(),
                    report: SetReport::Failed {
                        reason: "práca sa neočakávane prerušila".to_owned(),
                        restored: false,
                    },
                    left_out: Vec::new(),
                }));
            }
        }
        let ids = programs.iter().map(|program| &program.id);
        ids.chain(apps.iter().map(|app| &app.id))
            .for_each(|id| run.fail(id));
    }
    Ok(run.finish(problems))
}

/// Pripraví súbory programov a hlási, čo sa pri tom deje.
fn prepare<'p>(
    host: &Host<'p>,
    programs: &[&'p Program],
    downloads: &Downloads,
    stop: &AtomicBool,
    run: &RefCell<Run<'_>>,
    note: &mut dyn FnMut(&Reply),
) -> Vec<zora_helper::supply::Ready<'p>> {
    let mut step = |program: &Program, step| match step {
        Step::Done(report) => {
            let program = program.id.clone();
            note(&Reply::Program(ProgramResult { program, report }));
        }
        Step::WrongFile(reason) => run.borrow_mut().write(&format!(
            "{}: súbor v priečinku vedľa programu sa nepoužije: {reason}",
            program.title()
        )),
        Step::Verified(version) => run.borrow_mut().write(&format!(
            "{}: podpis súboru je v poriadku, je v ňom verzia {version}",
            program.name
        )),
        Step::Percent(percent) => {
            if percent == 0 {
                let (title, size) = (program.title(), program.megabytes());
                run.borrow_mut()
                    .write(&format!("Sťahuje sa {title}, {size}"));
            }
            let id = program.id.clone();
            (run.borrow().send)(Progress::Downloading { id, percent });
        }
    };
    let beside = host.beside.as_deref();
    host.shop
        .prepare(programs, beside, downloads, stop, &mut step)
}

/// Odinštaluje programy, ktoré pridala ZORA, a nič iné.
pub fn uninstall(
    session: Session<'_>,
    host: &Host<'_>,
    send: &dyn Fn(Progress),
) -> Result<Summary, String> {
    let _lock = lock(host)?;
    let added = host.shop.inventory.added()?;
    let ids: Vec<String> = added.into_iter().map(|(id, _)| id).collect();
    if ids.is_empty() {
        return Err("ZORA zatiaľ žiadny program nepridala.".to_owned());
    }
    let what = "odinštalovanie programov, ktoré pridala ZORA";
    let hidden = hidden(host, std::iter::empty());
    let mut run = Run::start(host, hidden, send, what, ids.len(), Task::Uninstall);
    run.tracker = Some(Tracker::undo(host));
    let run = RefCell::new(run);
    let mut session = ask_aloud(session, &run);
    let result = catch_unwind(AssertUnwindSafe(|| {
        session.uninstall(&ids, &mut |reply| run.borrow_mut().note(reply));
    }));
    drop(session);
    let mut run = run.into_inner();
    let mut problems = Vec::new();
    if let Err(payload) = result {
        problems.push(interrupted(&*payload));
        ids.iter().for_each(|id| run.fail(id));
    }
    Ok(run.finish(problems))
}

/// Vráti kontu aplikácie, ktoré mu ZORA odobrala, a nič iné.
pub fn restore(host: &Host<'_>, send: &dyn Fn(Progress)) -> Result<Summary, String> {
    let _lock = lock(host)?;
    let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
    let removed = apps::removed(&host.cleanup, data)?;
    if removed.is_empty() {
        return Err("Niet čo vrátiť.".to_owned());
    }
    let what = "vrátenie odobratých aplikácií";
    let hidden = hidden(host, std::iter::empty());
    let mut run = Run::start(host, hidden, send, what, removed.len(), Task::Restore);
    run.tracker = Some(Tracker::undo(host));
    let run = RefCell::new(run);
    let result = catch_unwind(AssertUnwindSafe(|| {
        for (id, item) in &removed {
            run.borrow_mut().note(&Reply::Started(id.clone()));
            let row = apps::restore(id, item, &host.cleanup, data);
            run.borrow_mut().add(row);
        }
    }));
    let mut run = run.into_inner();
    let mut problems = Vec::new();
    if let Err(payload) = result {
        problems.push(interrupted(&*payload));
        removed.iter().for_each(|(id, _)| run.fail(id));
    }
    Ok(run.finish(problems))
}

/// Do záznamu napíše, čo by sa zmenilo, a nezmení nič. `skipped` hovorí, prečo by sa voľby konta
/// vynechali.
pub fn show(settings: &[&Setting], host: &Host<'_>, skipped: Option<&str>) -> Summary {
    let what = format!("iba ukážka vybraných volieb ({})", settings.len());
    let hidden = hidden(host, typed(settings));
    let mut run = Run::start(host, hidden, &|_| {}, &what, settings.len(), Task::Set);
    run.shown = true;
    let mut rows = Vec::new();
    for setting in settings {
        rows.push(match skipped {
            Some(reason) if setting.scope == Scope::Account => {
                let report = SetReport::Skipped(reason.to_owned());
                let result = SetResult {
                    setting: setting.id.clone(),
                    report,
                    left_out: Vec::new(),
                };
                set_finding(&result, host.words)
            }
            _ => preview(setting, host.words),
        });
    }
    spare_point(settings, &mut rows);
    for row in rows {
        run.write_row(&row);
        run.done += 1;
        run.rows.push(row);
    }
    run.finish(host.problems.clone())
}

/// Do záznamu napíše, prečo sa beh ani nezačal.
pub fn refuse(host: &Host<'_>, reason: &str) {
    let hidden = hidden(host, std::iter::empty());
    let mut run = Run::start(host, hidden, &|_| {}, "beh bez otázok", 0, Task::Set);
    run.log.line("Práca sa nezačala");
    run.write(reason);
    run.log.line("Koniec záznamu.");
    run.save();
}

/// Čo človek do volieb napísal: názvy, odkazy, domovská stránka a údaje o sieťovom disku.
pub fn typed(settings: &[&Setting]) -> impl Iterator<Item = (Place, State)> {
    let typed = settings.iter().filter_map(|setting| setting.text());
    let typed = typed.map(|(field, text)| {
        let name = || State::Name(Name(text.to_owned()));
        let state = typed_state(field.name, text).unwrap_or_else(name);
        (field.name.place(), state)
    });
    let drives = settings.iter().filter_map(|setting| setting.drive());
    typed.chain(drives.flat_map(|drive| {
        let login = drive.user.clone().map(|user| Login {
            user,
            by_zora: true,
        });
        let connection = Connection {
            path: drive.path.clone(),
            remembered: true,
        };
        [
            (
                Place::NetworkLogin(drive.path.server()),
                State::NetworkLogin(login),
            ),
            (
                Place::NetworkDrive(drive.letter),
                State::NetworkDrive(Some(connection)),
            ),
        ]
    }))
}

/// Vráti posledný beh a s `close` ho uzavrie, aj keď sa niečo vrátiť nepodarí. Chybu vráti iba vtedy,
/// keď sa vracanie vôbec nezačalo.
pub fn undo(
    session: Session<'_>,
    close: bool,
    host: &Host<'_>,
    send: &dyn Fn(Progress),
) -> Result<Summary, String> {
    let _lock = lock(host)?;
    let planned = session.preview_undo(&session.last());
    let what = if close {
        "uzavretie posledného behu"
    } else {
        "vrátenie posledného behu"
    };
    let recorded = planned.iter().map(|result| &result.change);
    let hidden = hidden(
        host,
        recorded.flat_map(|change| {
            [&change.original, &change.applied].map(|state| (change.place.clone(), state.clone()))
        }),
    );
    let mut run = Run::start(host, hidden, send, what, planned.len(), Task::Undo);
    run.close = close;
    run.tracker = Some(Tracker::undo(host));
    let run = RefCell::new(run);
    let mut session = ask_aloud(session, &run);
    let result = catch_unwind(AssertUnwindSafe(|| {
        session.undo(close, &mut |reply| run.borrow_mut().note(reply))
    }));
    let needs_rights = session.last().needs_rights();
    drop(session);
    let mut run = run.into_inner();
    let problems = match result {
        Ok(undone) => undone.problems,
        Err(payload) => vec![interrupted(&*payload)],
    };
    run.rows = undo_findings(&run.undone, run.words, false);
    for mut row in undo_findings(&planned, run.words, true) {
        if run.rows.iter().all(|done| done.id != row.id) {
            (row.kind, row.label) = (Kind::Skipped, "Nevrátené");
            row.reason = problems.first().cloned();
            row.notes.clear();
            row.changes.clear();
            run.write_row(&row);
            run.done += 1;
            run.rows.push(row);
        }
    }
    let settled = run.undone.iter().all(|result| result.report.is_settled());
    let mut summary = run.finish(problems);
    if !settled && !close {
        let line = "Vrátenie môžeš skúsiť znova. Skoršie behy ZORA ponúkne, až keď tento uzavrieš.";
        summary.lines.push(line.to_owned());
        summary.close = vec![
            "Toto sa vrátiť nepodarilo. ZORA to ešte raz skúsi a čo nepôjde, ostane tak, ako to je.",
            "Na beh potom zabudne: vrátiť ho už nebude vedieť a nabudúce ponúkne skorší.",
        ];
        if needs_rights {
            summary.close.push(ASKS);
        }
    }
    Ok(summary)
}

/// Ukáže, čo by [`undo`] urobil. Iba číta. `local` prevedie čas behu na miestny.
pub fn undo_plan(
    session: &Session<'_>,
    words: Words<'_>,
    local: impl Fn(u64) -> Option<[u16; 6]>,
) -> UndoPlan {
    let last = session.last();
    let rows = undo_findings(&session.preview_undo(&last), words, true);
    let mut lines = Vec::new();
    let mut confirm = None;
    if rows.is_empty() {
        lines.push("Niet čo vrátiť.".to_owned());
    } else {
        if let Some([year, month, day, hour, minute, _]) = last.time().and_then(local) {
            lines.push(format!(
                "Vracia sa posledný beh z {day}. {month}. {year} o {hour}:{minute:02}."
            ));
        }
        let returned = |row: &&Finding| matches!(row.kind, Kind::Change | Kind::Failed);
        let returned: Vec<&str> = rows
            .iter()
            .filter(returned)
            .map(|r| r.id.as_str())
            .collect();
        if returned.is_empty() {
            confirm = Some("Uzavrieť beh");
            lines.push(
                "Z tohto behu už niet čo vrátiť. Keď ho uzavrieš, ZORA nabudúce ponúkne skorší."
                    .to_owned(),
            );
        } else {
            confirm = Some("Vrátiť zmeny");
            let catalog = words.catalog.iter();
            let computer = catalog.filter(|setting| setting.scope == Scope::Computer);
            let computer = computer
                .filter(|s| returned.contains(&s.id.as_str()))
                .count();
            let few = (2..5).contains(&returned.len());
            lines.push(format!(
                "{} sa {}: {computer} v počítači, {} v konte.",
                if few { "Vrátia" } else { "Vráti" },
                count(returned.len(), ["voľba", "voľby", "volieb"]),
                returned.len() - computer
            ));
        }
        if last.needs_rights() {
            lines.push(ASKS.to_owned());
        }
    }
    let problems = last.problems.iter();
    lines.extend(problems.map(|problem| format!("Časť sa vrátiť nedá: {problem}")));
    UndoPlan {
        lines,
        rows,
        confirm,
    }
}

/// Dve okná toho istého konta sa nesmú prepletať: druhé dostane zrozumiteľné odmietnutie. Zámok
/// zanikne aj s programom, ktorý spadol.
pub fn lock(host: &Host<'_>) -> Result<Option<File>, String> {
    // Bez priečinka konta sa mení iba počítač a tam sú behy oddelené záznamami.
    let Some(data) = &host.data else {
        return Ok(None);
    };
    let failed = |error| format!("Priečinok {} sa nedá použiť: {error}", data.display());
    fs::create_dir_all(data).map_err(failed)?;
    let mut options = File::options();
    let file = options.write(true).create(true).truncate(false);
    let file = file.open(data.join("praca.lock")).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => {
            Err("Práve pracuje iné okno ZORY. Počkaj, kým skončí, a skús to znova.".to_owned())
        }
        Err(TryLockError::Error(error)) => Err(failed(error)),
    }
}

/// Doplní názvy počítača, skupiny a disku, dnešné aj tie z voľby alebo zo záznamu, a server, adresár
/// a meno sieťového disku, odkazy a domovskú stránku. Mohli by prísť v texte chyby.
pub fn hidden(host: &Host<'_>, names: impl Iterator<Item = (Place, State)>) -> Hidden {
    let mut hidden = host.hidden.clone();
    // V názvoch súborov má meno počítača inú podobu.
    hidden.add(safe(&host.computer), "<počítač>");
    let system = host.words.system;
    let now = [Named::Computer, Named::Workgroup].into_iter();
    let now = now.filter_map(|named| Some((named.place(), State::Name(current(system, named)?))));
    let active = system.active_name().map(State::Name);
    let active = active.map(|name| (Place::ComputerName, name));
    let label = match system.read(&Place::VolumeLabel) {
        Ok(Reading::Found(label)) => Some((Place::VolumeLabel, label)),
        _ => None,
    };
    for (place, state) in names.chain(now).chain(active).chain(label) {
        // Konto s menom „meno“ prezradí iba to, keby ho vo vete programu nahradila značka.
        let ordinary = [
            "server", "meno", "heslo", "konto", "adresár", "adresar", "disk",
        ];
        let mut add = |text: &str, instead| {
            if !ordinary.contains(&text.to_lowercase().as_str()) {
                hidden.add(text.to_owned(), instead);
            }
        };
        match (place, state) {
            (Place::ComputerName, State::Name(Name(name))) => hidden.add(name, "<počítač>"),
            (Place::Workgroup, State::Name(Name(name))) => hidden.add(name, "<skupina>"),
            // Disk sa môže volať aj „Windows“, preto sa skryje iba tam, kde ide naozaj o názov.
            (Place::VolumeLabel, State::Label(label)) if !label.is_empty() => {
                hidden.add(format!("„{label}“"), "„<disk>“");
            }
            (Place::NetworkLogin(server), State::NetworkLogin(login)) => {
                add(server.as_ref(), "<server>");
                let user = login.map_or_else(String::new, |login| login.user.into());
                add(&user, "<meno>");
                user.split(['\\', '@']).for_each(|part| add(part, "<meno>"));
            }
            (Place::NetworkDrive(_), State::NetworkDrive(Some(connection))) => {
                let mut parts = connection.path.parts();
                parts
                    .next()
                    .into_iter()
                    .for_each(|part| add(part, "<server>"));
                parts.for_each(|part| add(part, "<adresár>"));
            }
            (place, state) => {
                let links = secrets(&place, &state);
                links.iter().for_each(|text| add(text, "<odkaz>"));
            }
        }
    }
    hidden
}

/// Povie oknu, že sa Windows pýta na povolenie, a do záznamu, ako dlho sa naň čakalo.
fn ask_aloud<'a>(mut session: Session<'a>, run: &'a RefCell<Run<'_>>) -> Session<'a> {
    let mut start = std::mem::replace(&mut session.helper, Box::new(|| Err(String::new())));
    session.helper = Box::new(move || {
        (run.borrow().send)(Progress::Asking);
        let asked = Instant::now();
        let link = start();
        let answer = if link.is_ok() { "áno" } else { "nie" };
        let waited = seconds(asked.elapsed());
        run.borrow_mut().write(&format!(
            "Povolenie na zmenu počítača: {answer} (po {waited})"
        ));
        link
    });
    session
}

/// Prečo sa práca prerušila, z toho, čo po sebe nechal pád.
fn interrupted(payload: &(dyn std::any::Any + Send)) -> String {
    let known = payload.downcast_ref::<String>().map(String::as_str);
    let known = known.or_else(|| payload.downcast_ref::<&str>().copied());
    let reason = known.unwrap_or("neznámy dôvod");
    format!("práca sa neočakávane prerušila ({reason})")
}

impl<'a> Run<'a> {
    fn start(
        host: &'a Host<'_>,
        hidden: Hidden,
        send: &'a dyn Fn(Progress),
        what: &str,
        total: usize,
        task: Task,
    ) -> Self {
        let [year, month, day, hour, minute, second] = host.now;
        let mut run = Run {
            words: host.words,
            hidden,
            task,
            close: false,
            shown: false,
            log: Log::start(host.data.as_deref(), file_name(&host.computer, host.now)),
            host,
            send,
            about: None,
            tracker: None,
            rows: Vec::new(),
            undone: Vec::new(),
            done: 0,
            total,
            start: Instant::now(),
            began: None,
        };
        run.log
            .line(&format!("ZORA {}: {what}", env!("CARGO_PKG_VERSION")));
        run.log.line(&format!(
            "Začiatok: {day}. {month}. {year} {hour}:{minute:02}:{second:02}"
        ));
        // Bez priečinka konta sa záznam nikam nezapíše.
        if host.data.is_some() {
            let computer = (host.about)();
            for (name, value) in computer.rows() {
                run.write(&format!("{name}: {value}"));
            }
            run.log.line(&computer.verdict());
            run.about = Some(computer);
        }
        for line in &host.intro {
            run.write(line);
        }
        run.log.line("");
        run
    }

    /// Zapíše text, v ktorom môže byť čokoľvek z počítača.
    fn write(&mut self, text: &str) {
        self.log.line(&self.hidden.clean(text));
    }

    fn note(&mut self, reply: &Reply) {
        let row = match reply {
            Reply::Started(id) => {
                if let Some(tracker) = &mut self.tracker {
                    tracker.change(self.host);
                }
                self.began = Some(Instant::now());
                return (self.send)(Progress::Started { id: id.clone() });
            }
            Reply::Set(result) => return self.add(set_finding(result, self.words)),
            Reply::Confirming => {
                let what = "Zoznam programov treba potvrdiť v okienku ZORY";
                self.log.line(what);
                return (self.send)(Progress::Confirming);
            }
            Reply::Program(result) => {
                return self.add(programs::finding(result, self.host.shop.programs));
            }
            Reply::Undone(result) => {
                self.undone.push(result.clone());
                let one = undo_findings(std::slice::from_ref(result), self.words, false);
                one.iter().for_each(|row| self.write_row(row));
                // Okno má v jednom riadku všetky doterajšie časti voľby.
                let mut same = self.undone.clone();
                same.retain(|other| other.setting == result.setting);
                let Some(row) = undo_findings(&same, self.words, false).pop() else {
                    return;
                };
                row
            }
            _ => return,
        };
        self.report(row);
    }

    /// Hotový riadok zapíše a ukáže.
    fn add(&mut self, row: Finding) {
        self.write_row(&row);
        self.rows.push(row.clone());
        self.report(row);
    }

    fn report(&mut self, row: Finding) {
        self.done += 1;
        (self.send)(Progress::Done {
            row: Box::new(row),
            done: self.done,
            total: self.total,
        });
    }

    /// Doplní výsledok programu alebo aplikácie, pri ktorých sa práca prerušila.
    fn fail(&mut self, id: &str) {
        if self.rows.iter().all(|row| row.id != id) {
            let reason = Some("práca sa neočakávane prerušila".to_owned());
            self.add(Finding::new(id, Kind::Failed, "Nepodarilo sa", reason));
        }
    }

    fn write_row(&mut self, row: &Finding) {
        let (number, total) = (self.done + 1, self.total);
        let line = format!("{number}/{total} {} [{}]", self.name(&row.id), row.id);
        if Item::parse(&row.id).is_some() {
            self.write(&line);
        } else {
            // Názov je z katalógu, nie z počítača.
            self.log.line(&line);
        }
        let took = self.began.take().map(|began| seconds(began.elapsed()));
        let took = took.map_or_else(String::new, |took| format!(" ({took})"));
        let reason = row.reason.as_ref();
        let reason = reason.map_or_else(String::new, |reason| format!(": {reason}"));
        self.write(&format!("    {}{took}{reason}", row.label));
        for change in &row.changes {
            let words = match change.private {
                None => None,
                Some(Private::Name) if self.task == Task::Undo => Some(("<nový>", "<pôvodný>")),
                Some(Private::Name) => Some(("<pôvodný>", "<nový>")),
                Some(Private::Words(from, to)) => Some((from, to)),
            };
            if let Some((from, to)) = words {
                // Všetko je z programu, nie z počítača.
                self.log
                    .line(&format!("    {}: {from} → {to}", change.name));
                continue;
            }
            self.write(&format!(
                "    {}: {} → {}",
                change.name, change.from, change.to
            ));
        }
        for text in &row.left_out {
            self.write(&format!("    časť sa vynechala: {text}"));
        }
        for note in &row.notes {
            self.write(&format!("    {note}"));
        }
    }

    fn name(&self, id: &str) -> String {
        let setting = find(self.words.catalog, id);
        let mut programs = self.host.shop.programs.iter();
        let program = programs.find(|program| program.id == id);
        let name = setting.map(|setting| setting.name.clone());
        let name = name.or_else(|| program.map(Program::title));
        let mut apps = self.host.cleanup.apps.iter();
        let name = name.or_else(|| Some(apps.find(|app| app.id == id)?.name.clone()));
        name.unwrap_or_else(|| "neznáma voľba".to_owned())
    }

    /// Uloží záznam. Beh bez otázok, ktorý nič nezmenil, nahradí predošlý taký.
    fn save(self) -> Saved {
        let (data, beside) = (self.host.data.as_deref(), self.host.beside.as_deref());
        let touched = |row: &Finding| matches!(row.kind, Kind::Changed | Kind::Failed);
        if self.host.unattended && !self.rows.iter().any(touched) {
            let name = unchanged_name(&self.host.computer);
            self.log.finish_unchanged(&name, data, beside);
            return Saved::default();
        }
        let saved = self.log.finish(beside);
        for folder in data.into_iter().chain(beside) {
            forget_old(folder, log::PREFIX, &self.host.computer, log::KEEP);
        }
        saved
    }

    /// Porovná stav pred behom a po ňom a zapíše to do záznamu.
    fn compare(&mut self) -> Option<View> {
        let tracker = self.tracker.take()?;
        let done = |row: &&Finding| row.kind == Kind::Changed;
        let changed = self
            .rows
            .iter()
            .any(|row| done(&row) || !row.changes.is_empty());
        let is_program = |row: &&Finding| row.id.starts_with(zora_core::programs::PREFIX);
        let programs = match self.task {
            Task::Set => Some(self.rows.iter().filter(done).filter(is_program).count()),
            Task::Uninstall => Some(0),
            Task::Undo | Task::Restore => None,
        };
        let view = tracker.finish(self.host, changed, programs)?;
        self.log.line("");
        for line in view.lines() {
            self.log.line(&line);
        }
        Some(view)
    }

    fn finish(mut self, problems: Vec<String>) -> Summary {
        let comparison = self.compare();
        let mut summary = summarize(
            self.rows.clone(),
            self.task,
            self.host.unattended,
            self.words,
        );
        summary.comparison = comparison;
        if self.shown {
            summary.title = SHOWN;
        }
        if self.close && problems.is_empty() && matches!(summary.title, FAILED | PARTLY) {
            summary.title = CLOSED;
            let line =
                "Čo sa vrátiť nepodarilo, ostáva tak, ako to je. Nabudúce príde na rad skorší beh.";
            summary.lines.push(line.to_owned());
        }
        let own = summary.lines.len();
        for problem in problems {
            summary.title = match summary.title {
                NOTHING_UNDONE | FAILED => FAILED,
                SHOWN => SHOWN,
                _ => PARTLY,
            };
            summary
                .lines
                .push(format!("Pozor: {}.", problem.trim_end_matches('.')));
        }
        self.log.line("");
        self.log.line(summary.title);
        for (index, line) in summary.lines.iter().enumerate() {
            // Prvé riadky sú slová programu; keby sa čistili, skupina „volieb“ by v nich svojou
            // značkou prezradila samu seba.
            if index < own {
                self.log.line(line);
            } else {
                self.log.line(&self.hidden.clean(line));
            }
        }
        let took = seconds(self.start.elapsed());
        self.log.line(&format!("Trvalo to {took}. Koniec záznamu."));
        let waits = self.host.data.as_ref();
        let saved = self.save();
        for (index, path) in saved.files.iter().enumerate() {
            let what = if index == 0 { "Záznam" } else { "Kópia" };
            summary.log.push(format!("{what}: {}", path.display()));
        }
        for problem in saved.problems {
            summary.log.push(format!("Záznam sa neuložil {problem}"));
        }
        summary.file = saved.files.into_iter().next();
        if summary.restart == Some(RESTART)
            && let Some(data) = waits
        {
            // Keď sa nedá zapísať, nová verzia sa zistí skôr. Na behu to nič nemení.
            let _ = File::create(data.join(WAITS));
        }
        summary
    }
}

const DONE: &str = "Hotovo";
const PARTLY: &str = "Hotovo iba čiastočne";
const FAILED: &str = "Nepodarilo sa";
const SHOWN: &str = "Iba ukážka, nič sa nezmenilo";
const NOTHING_SET: &str = "Netrebalo zmeniť nič";
const NOTHING_UNDONE: &str = "Nevrátilo sa nič";
const CLOSED: &str = "Beh je uzavretý";
const ASKS: &str = "Windows sa pri tom opýta na povolenie.";

/// Zoradí výsledky tak, aby to, čo si žiada pozornosť, bolo prvé, a povie ich spolu slovami.
fn summarize(mut rows: Vec<Finding>, task: Task, unattended: bool, words: Words<'_>) -> Summary {
    let undo = matches!(task, Task::Undo | Task::Restore);
    let amount = |kind| rows.iter().filter(|row| row.kind == kind).count();
    let changed = amount(Kind::Changed);
    let missed = amount(Kind::Failed) + amount(Kind::Skipped) + amount(Kind::Unknown);
    // Aj z voľby, ktorá sa nepodarila celá, sa mohla časť vrátiť.
    let some = changed > 0 || rows.iter().any(|row| !row.changes.is_empty());
    let title = match (some, missed) {
        (false, 0) if undo => NOTHING_UNDONE,
        (false, 0) => NOTHING_SET,
        (true, 0) => DONE,
        (false, _) => FAILED,
        _ => PARTLY,
    };
    // Čo sa počíta, čo sa s tým stalo a čo znamená, že netrebalo nič.
    let (what, done, already) = match task {
        Task::Set => ("volieb", "zmenené", "už bolo nastavené"),
        Task::Undo => ("volieb", "vrátené", "pôvodný stav už platil"),
        Task::Uninstall => ("programov", "odinštalované", "už bolo nastavené"),
        Task::Restore => ("aplikácií", "vrátené", "už v konte"),
    };
    let parts = [
        (done, changed),
        ("treba zmeniť", amount(Kind::Change)),
        (already, amount(Kind::AlreadySet)),
        ("medzitým zmenené inak, ostáva tak", amount(Kind::Kept)),
        ("ostáva staršia verzia", amount(Kind::Older)),
        ("vynechané", amount(Kind::Skipped)),
        ("nepodarilo sa", amount(Kind::Failed)),
        ("nedá sa zistiť", amount(Kind::Unknown)),
        ("netýka sa tohto počítača", amount(Kind::NotApplicable)),
    ];
    let parts = parts.iter().filter(|(_, amount)| *amount > 0);
    let parts: Vec<_> = parts.map(|(text, n)| format!("{text}: {n}")).collect();
    let mut lines = Vec::new();
    if !parts.is_empty() {
        lines.push(format!("Počet {what} – {}.", parts.join(", ")));
    }

    if task == Task::Set {
        lines.extend(apps::removed_lines(&rows));
    }

    let mut later: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut needs = Vec::new();
    let mut next = None;
    for row in rows.iter().filter(|row| row.kind == Kind::Changed) {
        let Some(setting) = words.catalog.iter().find(|setting| setting.id == row.id) else {
            continue;
        };
        if setting.restart == Restart::NextSignIn {
            // Ich názvy nie sú z katalógu, tento riadok sa však do záznamu nečistí.
            let line = "Programy po štarte sa zmenia až pri ďalšom prihlásení.";
            next.get_or_insert(line.to_owned());
            continue;
        }
        let waits = !is_active(words.system, setting);
        if let Some(when) = takes_effect(setting.restart).filter(|_| waits) {
            later.entry(when).or_default().push(&setting.name);
            needs.push(setting.restart);
        }
    }
    for (when, names) in later {
        lines.push(format!("Až {when} sa prejaví: {}.", names.join(", ")));
    }
    lines.extend(next);
    if rows.iter().any(|row| row.restart) {
        needs.push(Restart::Computer);
        lines.push("Práca s programami sa dokončí až po reštarte počítača.".to_owned());
    }
    // Reštart počítača nahradí aj nové prihlásenie.
    let need = if needs.contains(&Restart::Computer) {
        Some((RESTART, "reštartuj počítač"))
    } else if needs.contains(&Restart::SignOut) {
        let how = "odhlás sa a znova prihlás alebo reštartuj počítač";
        Some(("Treba nové prihlásenie", how))
    } else {
        None
    };
    if let Some((_, how)) = need {
        let alone = if unattended {
            " ZORA to bez otázok neurobí."
        } else {
            ""
        };
        lines.push(format!("Keď budeš mať uloženú prácu, {how}.{alone}"));
    }

    let retry = |row: &&Finding| {
        task == Task::Set && matches!(row.kind, Kind::Failed | Kind::Skipped | Kind::Unknown)
    };
    let retry = rows
        .iter()
        .filter(retry)
        .map(|row| row.id.clone())
        .collect();
    rows.sort_by_key(|row| match row.kind {
        Kind::Failed => 0,
        Kind::Skipped | Kind::Unknown => 1,
        Kind::Kept | Kind::Older => 2,
        Kind::Changed | Kind::Change => 3,
        Kind::AlreadySet => 4,
        Kind::NotApplicable | Kind::Empty | Kind::Invalid => 5,
    });
    Summary {
        title,
        lines,
        rows,
        restart: need.map(|(short, _)| short),
        retry,
        ..Summary::default()
    }
}

fn seconds(time: Duration) -> String {
    format!("{:.1} s", time.as_secs_f64()).replace('.', ",")
}
