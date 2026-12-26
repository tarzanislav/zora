//! Správa pre vývojára: jeden textový súbor, z ktorého sa dá pochopiť, čo sa na počítači stalo. Vznikne,
//! iba keď si ju človek vypýta, a ZORA ju nikam neposiela.
//!
//! Skladá sa zo súborov, ktoré môžu chýbať alebo byť poškodené; čo sa prečítať nedá, to v nej povie.
//! Každý riadok ešte raz prejde čistením.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use zora_core::catalog::Catalog;
use zora_core::choice::Choice;
use zora_helper::{Records, Session};

use crate::log::{Hidden, create, dated, forget_old, listed};
use crate::program::{Program, local_time};
use crate::run::{self, Host};
use crate::view::{Finding, inspect};
use crate::{apps, comparison, diary, log, site};

/// Jediný parameter, s ktorým ZORA vytvorí správu bez okna.
pub const SWITCH: &str = "--sprava";

/// Najväčšia správa v bajtoch.
pub const LIMIT: usize = 2 * 1024 * 1024;
/// Najviac z jedného záznamu behu. Denník má vlastný strop.
const MAX_LOG: usize = 200 * 1024;
/// Najdlhšia poznámka človeka v znakoch.
const MAX_NOTE: usize = 1000;
/// Začiatok názvu súboru a koľko správ sa uchová na každom mieste.
const PREFIX: &str = "sprava";
pub const KEEP: usize = 20;
const LOGS: usize = 3;
const DIARIES: usize = 2;
/// Koľko behov a chýb sa vymenuje.
const MAX_RUNS: usize = 20;
const MAX_TROUBLES: usize = 15;
/// Bez okna by zaseknutú správu nikto nezastavil.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// Či sa má vytvoriť správa bez okna. Parameter musí byť jediný a presný.
pub fn wanted() -> bool {
    let mut args = std::env::args_os().skip(1);
    args.next().is_some_and(|arg| arg == SWITCH) && args.next().is_none()
}

/// Rozpísaná správa.
struct Report {
    text: String,
    hidden: Hidden,
}

impl Report {
    /// Slová programu.
    fn line(&mut self, line: &str) {
        self.text.push_str(line.trim_end());
        self.text.push_str("\r\n");
    }

    fn title(&mut self, title: &str) {
        self.line("");
        self.line(&format!("===== {title} ====="));
    }

    /// Text, v ktorom môže byť čokoľvek. Riadky ostanú, ostatné riadiace znaky nie.
    fn foreign(&mut self, text: &str) {
        for line in text.lines() {
            let line = self.hidden.clean(line);
            self.line(&line);
        }
    }

    fn finish(mut self) -> String {
        const SHORTENED: &str = "\r\n… (správa je skrátená)\r\n";
        if self.text.len() > LIMIT {
            let end = self.text.floor_char_boundary(LIMIT - SHORTENED.len());
            self.text.truncate(end);
            self.text.push_str(SHORTENED);
        }
        self.text
    }
}

/// Čo z Windows do správy patrí a čo sa nedá zistiť z [`Host`].
pub struct Facts<'a> {
    pub site: &'a site::Site,
    /// Stav všetkých volieb, programov a aplikácií.
    pub findings: Result<Vec<Finding>, String>,
    /// Výsledok posledného behu správcu a posledný pád skrytej časti.
    pub last_texts: [Option<String>; 2],
    /// Záznamy Windows o páde programu.
    pub crashes: Result<Vec<String>, String>,
    /// Čo počítač hovorí o rýchlom spustení.
    pub fast_startup: String,
    /// Rozpísaný denník.
    pub current: Option<(String, String)>,
}

impl<'a> Facts<'a> {
    pub fn collect(site: &'a site::Site, findings: Result<Vec<Finding>, String>) -> Self {
        Self {
            site,
            findings,
            last_texts: site::last_texts(),
            crashes: site::crashes(),
            fast_startup: site::fast_startup(),
            current: diary::current(),
        }
    }
}

/// Zloží správu. Nič neukladá.
pub fn build(session: &Session<'_>, host: &Host<'_>, facts: &Facts<'_>, note: &str) -> String {
    let logs = logs(host);
    let diaries = diaries(host, facts.current.as_ref());
    // Názvy a server z posledného behu by mohli prísť v texte chyby.
    let last = session.last();
    let changes = last.records().flat_map(|record| &record.entries);
    let changes = changes.flat_map(|entry| &entry.changes);
    let names = changes.flat_map(|change| {
        [&change.original, &change.applied].map(|state| (change.place.clone(), state.clone()))
    });
    let mut report = Report {
        text: String::new(),
        hidden: run::hidden(host, names),
    };
    let [year, month, day, hour, minute, _] = local_time(None).unwrap_or(host.now);
    report.line(&diary::title(
        "správa pre vývojára",
        "nikam sa sama neposiela",
    ));
    report.line(&format!(
        "Vytvorená: {day}. {month}. {year} {hour}:{minute:02}"
    ));

    report.title("Súhrn");
    for line in facts.site.lines() {
        report.foreign(&line);
    }
    match logs.first() {
        Some((name, text)) => {
            report.foreign(&format!("Posledný beh ({name}):"));
            for line in result(text) {
                report.foreign(&format!("    {line}"));
            }
        }
        None => report.line("Posledný beh: na tomto počítači zatiaľ nebol"),
    }
    let troubles: Vec<&str> = diaries
        .iter()
        .rev()
        .flat_map(|(_, text)| diary::troubles(text))
        .collect();
    report.line(&format!("Chyby v denníkoch nižšie: {}", troubles.len()));
    for line in troubles.iter().rev().take(MAX_TROUBLES).rev() {
        report.foreign(&format!("    {}", diary::cut(line, 600)));
    }
    if !diary::is_on() {
        report.line("Podrobný denník je vypnutý.");
    }

    report.title("Čo sa stalo, slovami človeka");
    match diary::cut(note.trim(), MAX_NOTE).as_str() {
        "" => report.line("(nenapísal nič)"),
        note => report.foreign(note),
    }

    report.title("Počítač");
    let computer = (host.about)();
    for (name, value) in computer.rows() {
        report.foreign(&format!("{name}: {value}"));
    }
    report.foreign(&format!("Rýchle spustenie: {}", facts.fast_startup));
    report.line(&computer.verdict());

    report.title("Voľby, programy a aplikácie");
    match &facts.findings {
        Ok(findings) => findings.iter().for_each(|row| write_row(&mut report, row)),
        Err(error) => report.foreign(&format!("Nedajú sa zistiť: {error}")),
    }

    report.title("Behy, ktoré sa dajú vrátiť");
    match &session.account {
        Ok(records) => write_records(&mut report, "konto", records),
        Err(reason) => report.foreign(&format!("konto: {reason}")),
    }
    write_records(&mut report, "počítač", &*session.computer);
    write_removed(&mut report, host);

    report.title("Porovnanie pred a po");
    match comparison::last(host) {
        Some(view) => view.lines().iter().for_each(|line| report.line(line)),
        None => report.line("zatiaľ nie je"),
    }

    let [last_run, last_error] = &facts.last_texts;
    if let Some(text) = last_run {
        report.title("Posledný beh s právami správcu");
        report.foreign(text);
    }
    if let Some(text) = last_error {
        report.title("Posledný pád časti s právami správcu");
        report.foreign(text);
    }
    report.title("Čo si o páde Zora.exe zapísal Windows");
    match &facts.crashes {
        Ok(crashes) if crashes.is_empty() => report.line("nič"),
        Ok(crashes) => crashes.iter().for_each(|xml| report.foreign(&crash(xml))),
        Err(error) => report.foreign(&format!("Nedá sa prečítať: {error}")),
    }

    for (name, text) in &logs {
        let title = report.hidden.clean(&format!("Záznam {name}"));
        report.title(&title);
        report.foreign(text);
    }
    for (name, text) in &diaries {
        let title = report.hidden.clean(&format!("Denník {name}"));
        report.title(&title);
        report.foreign(text);
        if !diary::is_ended(text) {
            report.line("(koniec v ňom chýba: ešte sa píše, alebo program prestal nečakane)");
        }
    }
    report.finish()
}

fn write_row(report: &mut Report, row: &Finding) {
    let reason = row.reason.as_ref();
    let reason = reason.map_or_else(String::new, |reason| format!(": {reason}"));
    report.foreign(&format!("{} – {}{reason}", row.id, row.label));
    for change in &row.changes {
        // Názvy a iné súkromné hodnoty do správy nepatria, ani dnešné.
        if change.private.is_none() {
            report.foreign(&format!(
                "    {}: {} → {}",
                change.name, change.from, change.to
            ));
        }
    }
    for text in &row.left_out {
        report.foreign(&format!("    časť sa vynechá: {text}"));
    }
}

/// Kedy beh bol a ktoré voľby zmenil. Pôvodné hodnoty nie.
fn write_records(report: &mut Report, whose: &str, records: &dyn Records) {
    let mut numbers = match records.numbers() {
        Ok(numbers) => numbers,
        Err(error) => return report.foreign(&format!("{whose}: {error}")),
    };
    numbers.sort_unstable_by(|a, b| b.cmp(a));
    report.line(&format!("{whose}: {}", numbers.len()));
    for number in numbers.into_iter().take(MAX_RUNS) {
        let time = local_time(Some(number)).map_or_else(
            || number.to_string(),
            |[year, month, day, hour, minute, _]| {
                format!("{day}. {month}. {year} {hour}:{minute:02}")
            },
        );
        let what = match records.load(number) {
            Ok(record) if record.entries.is_empty() => "prázdny".to_owned(),
            Ok(record) => {
                let ids: Vec<String> = record.entries.into_iter().map(|e| e.setting).collect();
                ids.join(", ")
            }
            Err(error) => error,
        };
        report.foreign(&format!("    {time}: {}", diary::cut(&what, 4000)));
    }
}

/// Aplikácie, ktoré ZORA kontu odobrala. Majú vlastný záznam.
fn write_removed(report: &mut Report, host: &Host<'_>) {
    let Some(data) = &host.data else {
        return;
    };
    let line = match apps::removed(&host.cleanup, data) {
        Ok(removed) if removed.is_empty() => "žiadne".to_owned(),
        Ok(removed) => {
            let ids: Vec<String> = removed.into_iter().map(|(id, _)| id).collect();
            ids.join(", ")
        }
        Err(error) => error,
    };
    report.foreign(&format!("odobraté aplikácie: {}", diary::cut(&line, 4000)));
}

/// Posledné záznamy behov: názov a text.
fn logs(host: &Host<'_>) -> Vec<(String, String)> {
    let files = host.data.iter();
    let files = files.flat_map(|data| listed(data, |name| name.starts_with("log-")));
    files.take(LOGS).map(|path| read(&path, MAX_LOG)).collect()
}

/// Najnovší denník a k nemu najbližší s chybou alebo bez konca; bez takého predposledný.
pub fn diaries(host: &Host<'_>, current: Option<&(String, String)>) -> Vec<(String, String)> {
    let is_current = |path: &PathBuf| {
        let name = path.file_stem().map(|name| name.to_string_lossy());
        current.is_some_and(|(current, _)| name.is_some_and(|name| name == current.as_str()))
    };
    let files = host.data.iter();
    let files = files.flat_map(|data| diary::all(data, &host.computer));
    let mut found: Vec<(String, String)> = current.cloned().into_iter().collect();
    let others = files.filter(|path| !is_current(path));
    let mut others: Vec<_> = others.map(|path| read(&path, diary::LIMIT)).collect();
    if found.is_empty() && !others.is_empty() {
        found.push(others.remove(0));
    }
    let troubled = |(_, text): &(String, String)| {
        !diary::is_ended(text) || diary::troubles(text).next().is_some()
    };
    let second = others.iter().position(troubled).unwrap_or(0);
    found.extend(others.into_iter().nth(second));
    found.truncate(DIARIES);
    found
}

/// Názov súboru a jeho text. Z pridlhého ostane začiatok a koniec.
fn read(path: &Path, max: usize) -> (String, String) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Väčší súbor ZORA nepíše. Prečítať celý cudzí by mohlo zahltiť pamäť.
    let text = log::read(path, 4 * diary::LIMIT);
    let text = text.unwrap_or_else(|error| format!("(súbor sa nedá prečítať: {error})"));
    (name.into_owned(), shorten(text, max))
}

fn shorten(text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let (head, tail) = (max / 4, max - max / 4);
    let head = &text[..text.floor_char_boundary(head)];
    let tail = &text[text.ceil_char_boundary(text.len() - tail)..];
    format!("{head}\n… (stred je vynechaný) …\n{tail}")
}

/// Ako beh dopadol: posledný odsek jeho záznamu.
fn result(log: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = log
        .trim_end()
        .lines()
        .rev()
        .take_while(|line| !line.trim().is_empty())
        .take(12)
        .collect();
    lines.reverse();
    lines
}

/// Z udalosti Windows čas a údaje o páde. Meno počítača a konta je v inej časti, tá sa nečíta.
fn crash(xml: &str) -> String {
    let after = |start: &str| xml.split_once(start).map(|(_, rest)| rest);
    let time = after("SystemTime=").and_then(|rest| rest.split(['\'', '"']).nth(1));
    let data = xml.split("<Data").skip(1).filter_map(|part| {
        let (_, rest) = part.split_once('>')?;
        let (value, _) = rest.split_once("</Data>")?;
        let value = [
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&apos;", "'"),
        ]
        .iter()
        .fold(value.to_owned(), |text, (from, to)| text.replace(from, to));
        Some(value.replace("&amp;", "&"))
    });
    // Každý údaj má vlastný riadok, inak by čistenie cesty zobralo aj to za ňou.
    let data: Vec<String> = data.map(|value| format!("    {}", value.trim())).collect();
    format!(
        "{} (svetový čas)\n{}",
        time.unwrap_or("neznámy čas"),
        data.join("\n")
    )
}

/// Uloží správu. Radšej vedľa programu, odkiaľ sa ľahko odnesie, inak do profilu konta.
pub fn save(host: &Host<'_>, text: &str) -> Result<PathBuf, String> {
    let name = dated(PREFIX, &host.computer, local_time(None).unwrap_or(host.now));
    let mut reason = "niet kam".to_owned();
    if let Some(data) = &host.data {
        // Pri prvom spustení ešte nie je; ak nevznikne, povie to pokus nižšie.
        let _ = std::fs::create_dir_all(data);
    }
    for parent in host.beside.iter().chain(&host.data) {
        let saved = create(parent, &name).and_then(|(mut file, path)| {
            file.write_all(text.as_bytes())?;
            Ok(path)
        });
        match saved {
            Ok(path) => {
                forget_old(parent, PREFIX, &host.computer, KEEP);
                return Ok(path);
            }
            Err(error) => reason = error.to_string(),
        }
    }
    Err(format!("Správa sa nedá uložiť: {reason}"))
}

/// Zloží správu tak, ako ju chce okno aj núdzový spôsob.
pub fn compose(
    program: &Program,
    catalog: &Catalog,
    site: &site::Site,
    note: &str,
) -> Result<String, String> {
    program.with_startup(catalog, 0, |session, host| {
        let settings = host.words.catalog.iter().map(|setting| &setting.id);
        let programs = host.shop.programs.iter().map(|program| &program.id);
        let apps = host.cleanup.apps.iter().map(|app| &app.id);
        let choices = settings.chain(programs).chain(apps).map(|id| Choice {
            id: id.clone(),
            text: None,
        });
        let choices = choices.collect();
        let findings = inspect(host.words, &host.shop, &host.cleanup, choices, None);
        build(&session, host, &Facts::collect(site, findings), note)
    })
}

/// Vytvorí správu bez okna a bez WebView2 a povie, kde je. Zapisovať smie, iba keď by sa smelo otvoriť
/// aj okno: s právami správcu by zápis do priečinka konta mohol skončiť inde.
pub fn emergency(program: &Program, catalog: &Catalog) -> ExitCode {
    std::thread::spawn(|| {
        std::thread::sleep(PATIENCE);
        std::process::exit(1);
    });
    #[cfg(windows)]
    if program.window.may_show().is_err() {
        site::tell(&format!(
            "Správu ZORA teraz nevytvorí. Beží s právami správcu alebo pod iným kontom, než ktoré je \
             prihlásené, a vtedy do priečinka konta ani vedľa programu nezapisuje. Spusti ju bez \
             nich: stlač Win + R a napíš cestu k programu, medzeru a {SWITCH}."
        ));
        return ExitCode::FAILURE;
    }
    match create_file(program, catalog, "") {
        Ok(path) => {
            site::tell(&format!(
                "Správa pre vývojára je v súbore\n{}\n\nNikam sa neposlala, pošli ju sám.",
                path.display()
            ));
            ExitCode::SUCCESS
        }
        Err(error) => {
            site::tell(&error);
            ExitCode::FAILURE
        }
    }
}

/// Zloží správu a hneď ju uloží.
pub fn create_file(program: &Program, catalog: &Catalog, note: &str) -> Result<PathBuf, String> {
    let text = compose(program, catalog, &site::Site::new(program), note)?;
    program.with(catalog, 0, |_, host| save(host, &text))?
}
