//! Skúšky okna bez Windows: ohradenie stránky a celé behy na počítači v pamäti.

use std::cell::RefCell;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::ipc::Channel;
use zora_core::apps::App;
use zora_core::catalog::{ExplorerOption, Hive, RegistryData, ServiceStart, Setting};
use zora_core::choice::{Choice, choose};
use zora_core::describe::Words;
use zora_core::drive::{Drive, Form, Password, fill};
use zora_core::programs::Program;
use zora_core::record::{Change, Entry, Record};
use zora_core::secret::Secret;
use zora_core::startup::{Found, Program as StartupProgram, with_programs};
use zora_core::state::{Place, ServiceState, State};
use zora_core::system::{Reading, System, SystemError, Windows};
use zora_helper::protocol::{Reply, SetReport, SetResult, UndoReport, UndoResult, send};
use zora_helper::{Records, Session};

use crate::Work;
use crate::apps::Cleanup;
use crate::log::Hidden;
use crate::run::{Host, Progress, Summary, UndoPlan, set, undo, undo_plan};
use crate::suggestion::suggest;
use crate::view::{Kind, inspect, set_finding};

#[path = "../../crates/zora-core/tests/parts/account.rs"]
mod account;
#[path = "../../crates/zora-helper/tests/parts/store.rs"]
#[allow(dead_code)]
pub mod store;
#[path = "../../crates/zora-helper/tests/parts/support.rs"]
#[allow(dead_code)]
mod support;

pub mod apps;
mod browsers;
mod comparison;
mod profiles;
mod programs;
mod report;
mod startup;
mod updates;

use account::Account;
use apps::NO_APPS;
use store::{Server, Store, list};
pub use support::TestFolder;
use support::{
    Computer, DRIVE, EDGE, EXTENSIONS, GROUP, HELP, NAME, PLAY, catalog, named, start_with,
};

/// Sťahovanie, ktoré nikto nezrušil.
static STOP: AtomicBool = AtomicBool::new(false);

const CONFIG: &str = include_str!("../tauri.conf.json");
const CAPABILITY: &str = include_str!("../capabilities/main.json");
const BUILD: &str = include_str!("../build.rs");
/// Všetky príkazy stránky.
const MAIN: &str = concat!(include_str!("main.rs"), include_str!("updates.rs"));
const PAGE: &str = include_str!("../ui/index.html");
const SCRIPTS: [&str; 9] = [
    include_str!("../ui/help.js"),
    include_str!("../ui/main.js"),
    include_str!("../ui/profile.js"),
    include_str!("../ui/audit.js"),
    include_str!("../ui/startup.js"),
    include_str!("../ui/cleanup.js"),
    include_str!("../ui/updates.js"),
    include_str!("../ui/links.js"),
    include_str!("../ui/comparison.js"),
];
const STYLES: [&str; 9] = [
    include_str!("../ui/style.css"),
    include_str!("../ui/profile.css"),
    include_str!("../ui/audit.css"),
    include_str!("../ui/startup.css"),
    include_str!("../ui/help.css"),
    include_str!("../ui/cleanup.css"),
    include_str!("../ui/updates.css"),
    include_str!("../ui/links.css"),
    include_str!("../ui/comparison.css"),
];
/// Hodnota v prepínači vzhľadu a jeho súbor.
const LOOKS: [(&str, &str); 3] = [
    ("horizon", include_str!("../ui/horizon.css")),
    ("windows", include_str!("../ui/windows.css")),
    ("tiles", include_str!("../ui/tiles.css")),
];

#[test]
fn version_has_a_single_source() {
    // verzia v nastavení okna by sa mohla rozísť s Cargo.toml
    assert!(!CONFIG.contains("\"version\""));
}

#[test]
fn window_stays_locked_down() {
    assert!(CONFIG.contains(r#""default-src": "'none'""#));
    assert!(!CONFIG.contains("unsafe-"));
    assert!(!CONFIG.contains("dangerous"));
    assert!(CONFIG.contains(r#""freezePrototype": true"#));
}

/// Každý ďalší príkaz okna treba najprv premyslieť v docs/bezpecnost.md.
#[test]
fn window_has_only_known_commands() {
    let commands = [
        "overview",
        "inspect",
        "apply",
        "last",
        "undo",
        "stop",
        "added",
        "uninstall",
        "removed",
        "restore",
        "show_log",
        "profiles",
        "load_profile",
        "save_profile",
        "audit",
        "comparison",
        "startup_programs",
        "signature",
        "open_settings",
        "restart",
        "note_activity",
        "keep_diary",
        "clear_diaries",
        "preview_report",
        "save_report",
        "check_version",
        "fetch_version",
        "skip_version",
        "keep_checking",
        "show_release",
    ];
    let list = BUILD.split_once("COMMANDS: &[&str] = &[").unwrap().1;
    let list = list
        .split_once("];")
        .unwrap()
        .0
        .split('"')
        .skip(1)
        .step_by(2);
    assert_eq!(list.collect::<Vec<_>>(), commands);
    let allowed: Vec<&str> = CAPABILITY
        .split('"')
        .filter(|t| t.starts_with("allow-"))
        .collect();
    let expected = commands.map(|name| format!("allow-{}", name.replace('_', "-")));
    assert_eq!(allowed, expected);
    assert!(!CAPABILITY.contains("core:") && !CAPABILITY.contains("default"));
    assert_eq!(MAIN.matches("#[tauri::command").count(), commands.len());
    // Reštart, vrátenie zmien aj aplikácií, odinštalovanie a ukázanie záznamu od stránky neprijmú
    // žiadny údaj, iba kam hlásiť priebeh a či beh uzavrieť. Pri profile stačí názov a jedno z dvoch miest, pri ukladaní overovaný `Draft`.
    for (command, inputs) in [
        ("last", 0),
        ("undo", 2),
        ("stop", 0),
        ("added", 0),
        ("uninstall", 1),
        ("removed", 0),
        ("restore", 1),
        ("show_log", 0),
        ("overview", 0),
        ("profiles", 0),
        ("load_profile", 2),
        ("save_profile", 1),
        ("audit", 0),
        ("comparison", 0),
        ("startup_programs", 0),
        ("signature", 1),
        ("open_settings", 1),
        ("restart", 0),
        ("note_activity", 1),
        ("keep_diary", 1),
        ("clear_diaries", 0),
        ("preview_report", 1),
        ("save_report", 2),
        // Ktorú verziu stiahnuť, odkiaľ a kam, stránka povedať nevie.
        ("check_version", 1),
        ("fetch_version", 0),
        ("skip_version", 0),
        ("keep_checking", 1),
        ("show_release", 0),
    ] {
        let start = MAIN.find(&format!("fn {command}(")).unwrap();
        let header = &MAIN[start..][..MAIN[start..].find('{').unwrap()];
        let types = header.matches(": ").count();
        let own = header.matches(": State<").count() + header.matches(": WebviewWindow").count();
        assert_eq!(types - own, inputs, "{header}");
        let known = [
            "progress: Channel<Progress>",
            "close: bool",
            "shelf: Shelf",
            "name: String",
            "draft: Draft",
            "page: Page",
            "activity: Activity",
            "on: bool",
            "note: String",
            "shown: bool",
            "asked: bool",
            "item: Item",
        ];
        let known = known.iter().filter(|input| header.contains(*input));
        assert_eq!(known.count(), inputs);
    }
}

/// Program, ktorý naschvál spadne, je iba na skúšku denníka.
#[test]
fn released_program_never_crashes_on_purpose() {
    let release = [
        include_str!("../../.github/actions/zostavenie/action.yml"),
        include_str!("../../.github/workflows/vydanie.yml"),
        include_str!("../../.cargo/config.toml"),
    ];
    for sign in ["skusobny", "--features", "--all-features"] {
        assert!(!release.concat().contains(sign));
    }
    assert!(!include_str!("../Cargo.toml").contains("default ="));
}

/// Bez obalu by príkaz v denníku chýbal a jeho pád by stránku nechal navždy čakať.
#[test]
fn every_command_is_in_the_diary() {
    let silent = ["overview", "stop", "note_activity"];
    for command in MAIN.split("#[tauri::command").skip(1) {
        let name = command.split_once("fn ").unwrap().1;
        let name = name.split_once('(').unwrap().0;
        let body = command.split_once("\n}\n").unwrap().0;
        let noted = body.contains(&format!("diary::command(\"{name}\""));
        assert_eq!(noted, !silent.contains(&name), "{name}");
    }
}

#[test]
fn page_has_no_inline_code_or_remote_content() {
    assert!(!PAGE.contains("<style") && !PAGE.contains("style="));
    assert!(!PAGE.contains(" on") && !PAGE.contains("http"));
    assert_eq!(PAGE.matches("<script").count(), SCRIPTS.len());
    for file in [
        "help.js",
        "main.js",
        "profile.js",
        "audit.js",
        "startup.js",
        "cleanup.js",
        "updates.js",
        "links.js",
        "comparison.js",
    ] {
        assert!(PAGE.contains(&format!(r#"<script src="{file}" defer></script>"#)));
    }
    // údaje sa do stránky vkladajú iba ako text
    for danger in ["HTML", "eval", "http", "setTimeout", "setInterval"] {
        assert!(!SCRIPTS.concat().contains(danger), "{danger}");
    }
}

#[test]
fn every_look_is_offered_and_needs_nothing_from_outside() {
    assert_eq!(PAGE.matches("<option").count(), LOOKS.len());
    assert!(PAGE.contains(r#"<html lang="sk" data-look="horizon">"#));
    for (name, style) in LOOKS {
        assert!(PAGE.contains(&format!(r#"<option value="{name}">"#)));
        assert!(PAGE.contains(&format!(r#"href="{name}.css""#)));
        assert!(style.contains(&format!(r#"[data-look="{name}"] {{"#)));
    }
    for style in LOOKS.map(|(_, style)| style).into_iter().chain(STYLES) {
        // v pokoji sa nič nehýbe a nič sa nesťahuje
        for danger in ["url(", "@import", "@font-face", "animation", "http"] {
            assert!(!style.contains(danger), "{danger}");
        }
    }
}

const REFUSED: &str = "práva správcu neboli potvrdené, na počítači sa nič nezmenilo";
const ZONE: &str = "pocitac.casove-pasmo";

/// Prehľad počítača, do ktorého sa dostalo meno konta aj počítača.
fn about() -> zora_core::computer::Computer {
    use zora_core::computer::{Computer, Device};
    Computer {
        windows: support::Computer::default().windows().ok(),
        maker: Some("Výrobca".to_owned()),
        model: Some("Eva-PC".to_owned()),
        memory: Some(4 << 30),
        solid: Some(false),
        devices: Some(vec![Device {
            name: Some("Karta Eva".to_owned()),
            problem: 28,
        }]),
        startup: Some(vec!["Nástroj Eva".to_owned()]),
        ..Computer::default()
    }
}

/// Návrh v podobe, akú dostane stránka. Počítač sa pritom iba číta.
#[test]
fn suggestion_for_the_page_has_everything_and_changes_nothing() {
    let bench = Bench::new("navrh");
    let made = suggest(&about(), &bench.catalog, &bench.computer, &NO_APPS).unwrap();
    let json = serde_json::to_value(&made).unwrap();
    assert!(
        json["summary"]
            .as_str()
            .unwrap()
            .contains("„Slabý počítač“")
    );
    let proposals = json["proposals"].as_array().unwrap();
    assert_eq!(
        (proposals.len(), &proposals[0]["recommended"]),
        (3, &true.into())
    );
    let picks = proposals[0]["picks"].as_array().unwrap();
    assert!(picks.contains(&serde_json::json!([HELP, true])));
    assert_eq!(json["advice"][0]["page"], "optional-updates");
    assert!(json["rows"].as_array().unwrap().len() > 8);
    assert_eq!(bench.computer.write_count(), 0);
}

/// Vymyslený počítač Eva-PC s kontom Eva, na ktorom beží okno aj skrytá časť.
struct Bench {
    /// Názov počítača, spravidla Eva-PC.
    name: String,
    catalog: Vec<Setting>,
    /// Programy po štarte, ktoré na ňom sú; ich voľby sú aj v `catalog`.
    startup: Vec<StartupProgram>,
    computer: Computer,
    data: TestFolder,
    shared: TestFolder,
    beside: TestFolder,
    progress: RefCell<Vec<Progress>>,
    /// Zoznam programov, čo je z nich nainštalované a server, z ktorého sa sťahujú.
    programs: Vec<Program>,
    store: Store,
    server: Server,
    /// Balíky konta. Bez zoznamu z neho ZORA nič neponúka.
    account: Account,
    apps: Vec<App>,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self {
            name: "Eva-PC".to_owned(),
            catalog: catalog(),
            startup: Vec::new(),
            computer: Computer::default(),
            data: TestFolder::new(&format!("{name}-Eva")),
            shared: TestFolder::new(&format!("{name}-pocitac")),
            beside: TestFolder::new(&format!("{name}-program")),
            progress: RefCell::default(),
            programs: list(),
            store: Store::default(),
            server: Server::default(),
            account: Account::new(),
            apps: zora_core::apps::embedded().unwrap(),
        }
    }

    fn session(&self) -> Session<'_> {
        Session {
            catalog: &self.catalog,
            system: Box::new(self.computer.clone()),
            account: Ok(self.data.records()),
            computer: Box::new(self.shared.records()),
            helper: Box::new(|| {
                let settings = with_programs(&catalog(), &self.startup);
                let (window, _) = start_with(&self.computer, &self.shared.0, settings, &self.store);
                Ok(Box::new(window))
            }),
        }
    }

    fn refused(&self) -> Session<'_> {
        Session {
            helper: Box::new(|| Err(REFUSED.to_owned())),
            ..self.session()
        }
    }

    fn words(&self) -> Words<'_> {
        Words {
            catalog: &self.catalog,
            system: &self.computer,
        }
    }

    fn host(&self) -> Host<'_> {
        Host {
            words: self.words(),
            shop: self.store.shop(&self.programs, &self.server),
            cleanup: Cleanup {
                apps: &self.apps,
                packages: &self.account,
                problem: None,
            },
            startup: Found {
                programs: self.startup.clone(),
                strange: 0,
            },
            data: Some(self.data.0.clone()),
            beside: Some(self.beside.0.clone()),
            computer: self.name.clone(),
            hidden: Hidden::new([
                ("Eva".to_owned(), "<konto>"),
                (self.name.clone(), "<počítač>"),
                (self.data.0.display().to_string(), "%LOCALAPPDATA%"),
            ]),
            now: [2026, 12, 22, 9, 5, 7],
            about,
            meter: comparison::METER,
            intro: Vec::new(),
            problems: Vec::new(),
            unattended: false,
        }
    }

    fn set(&self, session: Session<'_>, ids: &[&str]) -> Result<Summary, String> {
        let choices: Vec<_> = ids.iter().map(|id| (*id, None)).collect();
        self.set_texts(session, &choices)
    }

    fn set_texts(
        &self,
        session: Session<'_>,
        choices: &[(&str, Option<&str>)],
    ) -> Result<Summary, String> {
        self.progress.borrow_mut().clear();
        let find = |id: &str| self.catalog.iter().find(|s| s.id == id).unwrap();
        let settings = choices.iter().map(|(id, text)| find(id).filled(*text));
        let settings: Vec<Setting> = settings.collect::<Result<_, _>>().unwrap();
        let settings: Vec<&Setting> = settings.iter().collect();
        let send = |message| self.progress.borrow_mut().push(message);
        set(session, &settings, &[], &[], &self.host(), &STOP, &send)
    }

    fn undo(&self, session: Session<'_>) -> Summary {
        self.progress.borrow_mut().clear();
        let send = |message| self.progress.borrow_mut().push(message);
        undo(session, false, &self.host(), &send).unwrap()
    }

    fn close(&self, session: Session<'_>) -> Summary {
        undo(session, true, &self.host(), &|_| {}).unwrap()
    }

    fn plan(&self) -> UndoPlan {
        undo_plan(&self.session(), self.words(), |_| {
            Some([2026, 12, 22, 9, 5, 7])
        })
    }

    fn asked(&self) -> usize {
        let progress = self.progress.borrow();
        progress.iter().filter(|p| **p == Progress::Asking).count()
    }

    /// Text posledného záznamu. Zakaždým overí, že je celý, v oboch kópiách a bez mien.
    fn log(&self, summary: &Summary) -> String {
        let path = summary.file.as_ref().unwrap();
        assert!(path.starts_with(self.data.0.join("logy")), "{path:?}");
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("log-Eva-PC-2026-12-22-090507"), "{name}");
        let text = fs::read_to_string(path).unwrap();
        let copy = self.beside.0.join("logy").join(name);
        assert_eq!(fs::read_to_string(copy).unwrap(), text);
        assert!(!text.contains("Eva"), "{text}");
        assert!(text.ends_with("Koniec záznamu.\r\n"), "{text}");
        assert_eq!(summary.log.len(), 2);
        text
    }
}

fn kinds(summary: &Summary) -> Vec<(&str, Kind)> {
    let rows = summary.rows.iter();
    rows.map(|row| (row.id.as_str(), row.kind)).collect()
}

fn help_place() -> Place {
    Place::Registry {
        hive: Hive::LocalMachine,
        key: r"SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services".to_owned(),
        value: "fAllowToGetHelp".to_owned(),
    }
}

/// Počítač, ktorému sa zápis do určeného miesta nepodarí tak, ako povie `fail`.
#[derive(Clone)]
struct Broken {
    inner: Computer,
    fail: fn(&Place) -> Option<SystemError>,
}

impl System for Broken {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.inner.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.inner.read(place)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        match (self.fail)(place) {
            Some(error) => Err(error),
            None => self.inner.write(place, state),
        }
    }
}

#[test]
fn whole_run_reports_progress_summary_and_log() {
    let bench = Bench::new("beh");
    let summary = bench
        .set(bench.session(), &[ZONE, EDGE, HELP, EXTENSIONS])
        .unwrap();
    assert_eq!(summary.title, "Hotovo");
    assert_eq!(
        kinds(&summary),
        [
            (EDGE, Kind::Changed),
            (HELP, Kind::Changed),
            (EXTENSIONS, Kind::Changed),
            (ZONE, Kind::NotApplicable),
        ]
    );
    assert_eq!(
        summary.lines,
        [
            "Počet volieb – zmenené: 3, netýka sa tohto počítača: 1.",
            "Až po reštarte počítača sa prejaví: Vypnúť Pomoc na diaľku.",
            "Keď budeš mať uloženú prácu, reštartuj počítač."
        ]
    );
    assert!(summary.restart == Some("Treba reštart") && summary.retry.is_empty());

    assert_eq!(bench.asked(), 1);
    let progress = bench.progress.borrow();
    let done = progress.iter().filter_map(|message| match message {
        Progress::Done { row, done, total } => Some((row.id.as_str(), *done, *total)),
        _ => None,
    });
    let done: Vec<_> = done.collect();
    assert_eq!(
        done,
        [(ZONE, 1, 4), (EDGE, 2, 4), (HELP, 3, 4), (EXTENSIONS, 4, 4)]
    );

    let text = bench.log(&summary);
    for part in [
        "nastavenie vybraných volieb (4)\r\nZačiatok: 22. 12. 2026 9:05:07\r\nWindows: 11 Pro, zostava 26200\r\n",
        "\r\nVýrobca a model: Výrobca, <počítač>\r\nDruh: nezistené\r\n",
        "\r\nZariadenia s chybou: 1 – Karta <konto> (bez ovládača)\r\n",
        "\r\nProgramy po štarte: 1\r\n",
        "\r\nSlabší počítač: 4 GB pamäte, pevný disk.\r\n\r\n1/4 ",
        "1/4 Časové pásmo stredoeurópske [pocitac.casove-pasmo]\r\n    Netýka sa: ",
        "Povolenie na zmenu počítača: áno (po 0,",
        "3/4 Vypnúť Pomoc na diaľku [pocitac.pomoc-na-dialku]\r\n    Zmenené (0,",
        "    Pomoc na diaľku: rozhoduje Windows → zakázaná\r\n",
        "    prípony súborov: vypnuté → zapnuté\r\n",
        "\r\nHotovo\r\nPočet volieb – ",
        "Trvalo to 0,",
    ] {
        assert!(text.contains(part), "chýba „{part}“:\n{text}");
    }
    // Názvy programov po štarte vidí iba človek v okne.
    assert!(!text.contains("Nástroj"));
}

#[test]
fn nothing_to_change_never_asks_for_rights() {
    let bench = Bench::new("nic");
    bench.set(bench.session(), &[EDGE, EXTENSIONS]).unwrap();
    let writes = bench.computer.write_count();
    let summary = bench.set(bench.session(), &[EDGE, EXTENSIONS]).unwrap();
    assert_eq!(summary.title, "Netrebalo zmeniť nič");
    assert_eq!(summary.lines, ["Počet volieb – už bolo nastavené: 2."]);
    assert_eq!((bench.asked(), bench.computer.write_count()), (0, writes));
    // rovnaká sekunda, a predsa vlastný súbor
    assert!(
        summary
            .file
            .as_ref()
            .unwrap()
            .to_str()
            .unwrap()
            .ends_with("090507-2.txt")
    );
    bench.log(&summary);
}

#[test]
fn new_sign_in_is_told_apart_from_a_restart() {
    let bench = Bench::new("prihlasenie");
    let summary = bench
        .set(bench.session(), &["konto.hladanie-bez-webu"])
        .unwrap();
    assert_eq!(summary.restart, Some("Treba nové prihlásenie"));
    let line = "Keď budeš mať uloženú prácu, odhlás sa a znova prihlás alebo reštartuj počítač.";
    assert!(
        summary.lines.iter().any(|l| l == line),
        "{:?}",
        summary.lines
    );
}

/// Reštart smie prísť iba po behu, ktorý ho potrebuje, a nikdy počas práce.
#[test]
fn restart_is_refused_until_a_run_needs_it() {
    let work = Work::default();
    let asked = std::cell::Cell::new(0);
    let restart = || {
        work.allow_restart(|| {
            asked.set(asked.get() + 1);
            Ok(())
        })
    };
    let channel = Channel::new(|_| Ok(()));
    let run = |needed: Option<&'static str>| {
        let busy = work.begin(&channel).unwrap();
        assert!(restart().is_err());
        let summary = Summary {
            restart: needed,
            ..Summary::default()
        };
        work.finish(Ok(summary)).unwrap();
        assert!(restart().is_err());
        drop(busy);
    };
    assert!(restart().is_err());
    run(None);
    assert!(restart().is_err());
    run(Some("Treba reštart"));
    assert_eq!((restart(), asked.get()), (Ok(()), 1));
    // Ďalší beh, ktorý ho už nepotrebuje alebo sa ani nezačal, ponuku zruší.
    run(None);
    assert!(restart().is_err());
    run(Some("Treba reštart"));
    drop(work.begin(&channel).unwrap());
    assert_eq!((restart().is_err(), asked.get()), (true, 1));
}

#[test]
fn refused_rights_are_an_ordinary_result() {
    let bench = Bench::new("uac");
    let summary = bench.set(bench.refused(), &[HELP, EXTENSIONS]).unwrap();
    assert_eq!(summary.title, "Hotovo iba čiastočne");
    assert_eq!(
        kinds(&summary),
        [(HELP, Kind::Skipped), (EXTENSIONS, Kind::Changed)]
    );
    assert_eq!(summary.rows[0].reason.as_deref(), Some(REFUSED));
    assert_eq!(summary.retry, [HELP]);
    assert_eq!(summary.restart, None);
    let text = bench.log(&summary);
    assert!(
        text.contains("Povolenie na zmenu počítača: nie (po 0,"),
        "{text}"
    );
    assert!(
        text.contains(&format!("    Vynechané: {REFUSED}\r\n")),
        "{text}"
    );

    let summary = bench.set(bench.session(), &[HELP]).unwrap();
    assert_eq!(summary.title, "Hotovo");

    let summary = bench.undo(bench.refused());
    assert_eq!(summary.title, "Nepodarilo sa");
    assert_eq!(kinds(&summary), [(HELP, Kind::Skipped)]);
    assert!(summary.lines.last().unwrap().contains(REFUSED));
    bench.log(&summary);
    assert_eq!(bench.undo(bench.session()).title, "Hotovo");
}

#[test]
fn failed_part_is_told_and_the_rest_continues() {
    let bench = Bench::new("chyba");
    let mut session = bench.session();
    session.system = Box::new(Broken {
        inner: bench.computer.clone(),
        fail: |_| {
            Some(SystemError::Other(
                r"\\server\adresar: odmietol Eva-PC".to_owned(),
            ))
        },
    });
    let summary = bench.set(session, &[PLAY, EXTENSIONS]).unwrap();
    assert_eq!(summary.title, "Hotovo iba čiastočne");
    assert_eq!(
        kinds(&summary),
        [(EXTENSIONS, Kind::Failed), (PLAY, Kind::Changed)]
    );
    let text = bench.log(&summary);
    let expected = "s): <cesta v sieti>: odmietol <počítač>; všetko je ako predtým";
    assert!(text.contains(expected), "{text}");
}

/// Žiadny z názvov v zázname nesmie byť, ani inou veľkosťou písmen.
#[track_caller]
fn without_names(text: &str, names: &[&str]) {
    for name in names {
        let found = text.to_lowercase().contains(&name.to_lowercase());
        assert!(!found, "v zázname je {name}:\n{text}");
    }
}

#[test]
fn names_are_changed_and_undone_without_reaching_the_log() {
    let names = ["Dielna-7", "Povodna Sk", "ZOR-22", "PC-01"];
    let [old_name, old_group, group, name] = names;
    let mut bench = Bench::new("nazvy");
    bench.computer = Computer::with_names(old_name, old_group);
    let typed = [(GROUP, Some(group)), (NAME, Some(name))];
    let summary = bench.set_texts(bench.session(), &typed).unwrap();
    assert_eq!(summary.title, "Hotovo");
    assert!(summary.restart.is_some());
    // v okne vidno z čoho na čo
    let change = &summary.rows[1].changes[0];
    assert_eq!((&*change.from, &*change.to), (old_name, name));
    assert!(summary.rows[1].notes[0].contains("ostatné počítače"));
    let text = bench.log(&summary);
    without_names(&text, &names);
    for part in [
        "    pracovná skupina: <pôvodný> → <nový>\r\n",
        "    názov počítača: <pôvodný> → <nový>\r\n",
        "Až po reštarte počítača sa prejaví: Pracovná skupina, Názov počítača.",
    ] {
        assert!(text.contains(part), "chýba „{part}“:\n{text}");
    }
    // na vrátenie však v počítači byť musia
    let record = bench.shared.records();
    let record = record.load(record.numbers().unwrap()[0]).unwrap();
    assert_eq!(record.entries[1].changes[0].original, named(old_name));

    let writes = bench.computer.write_count();
    let summary = bench.set_texts(bench.session(), &typed).unwrap();
    assert_eq!(summary.title, "Netrebalo zmeniť nič");
    assert_eq!(bench.computer.write_count(), writes);
    let text = bench.log(&summary);
    without_names(&text, &names);
    assert!(text.contains("beží ako <počítač>"), "{text}");

    // skupinu medzitým zmenil niekto iný
    bench.computer.put(Place::Workgroup, named("INA-9"));
    let plan = bench.plan();
    assert!(plan.rows[1].notes[0].contains("„INA-9“"));
    let summary = bench.undo(bench.session());
    let text = bench.log(&summary);
    without_names(&text, &names);
    without_names(&text, &["INA-9"]);
    assert!(text.contains("    názov počítača: <nový> → <pôvodný>\r\n"));
    assert!(text.contains("zmenil na „<skupina>“"), "{text}");
    assert_eq!(
        bench.computer.get(&Place::ComputerName),
        Some(named(old_name))
    );
}

/// Vrátený názov počítača platí stále, reštart kvôli nemu netreba.
#[test]
fn name_returned_before_a_restart_needs_no_restart() {
    let mut bench = Bench::new("nazvy-restart");
    bench.computer = Computer::with_names("Dielna-7", "POVODNA");
    let typed = [(NAME, Some("PC-01"))];
    assert!(
        bench
            .set_texts(bench.session(), &typed)
            .unwrap()
            .restart
            .is_some()
    );
    let summary = bench.undo(bench.session());
    assert_eq!((summary.title, summary.restart), ("Hotovo", None));
    assert_eq!(summary.lines, ["Počet volieb – vrátené: 1."]);

    // Iná vrátená voľba si reštart žiada ďalej, a keď sa medzitým reštartovalo, tak aj názov.
    let typed = [(NAME, Some("PC-01")), ("pocitac.pomoc-na-dialku", None)];
    bench.set_texts(bench.session(), &typed).unwrap();
    let summary = bench.undo(bench.session());
    let line = "Až po reštarte počítača sa prejaví: Vypnúť Pomoc na diaľku.";
    assert!(summary.restart.is_some() && summary.lines.iter().any(|l| l == line));
    bench.set_texts(bench.session(), &typed[..1]).unwrap();
    bench.computer = Computer::with_names("PC-01", "POVODNA");
    let summary = bench.undo(bench.session());
    assert!(summary.restart.is_some() && summary.lines[1].ends_with(": Názov počítača."));
}

#[test]
fn name_in_an_error_is_hidden_too() {
    let mut bench = Bench::new("nazvy-chyba");
    bench.computer = Computer::with_names("Dielna-7", "POVODNA");
    let mut session = bench.session();
    session.helper = Box::new(|| Err("Dielna-7 a pc-01 odmietli zor-22 v POVODNA".to_owned()));
    let typed = [(GROUP, Some("ZOR-22")), (NAME, Some("PC-01"))];
    let summary = bench.set_texts(session, &typed).unwrap();
    assert_eq!(summary.title, "Nepodarilo sa");
    let text = bench.log(&summary);
    without_names(&text, &["Dielna-7", "POVODNA", "ZOR-22", "PC-01"]);
    let hidden = "<počítač> a <počítač> odmietli <skupina> v <skupina>";
    assert!(text.contains(hidden), "{text}");
}

#[test]
fn unreadable_profile_folder_is_told_without_its_name() {
    let bench = Bench::new("priecinok");
    fs::write(bench.data.0.join("7.json"), "x").unwrap();
    let summary = bench.undo(bench.session());
    assert_eq!(summary.title, "Nepodarilo sa");
    let text = bench.log(&summary);
    assert!(text.contains("%LOCALAPPDATA%"), "{text}");
}

#[test]
fn crashed_work_still_leaves_a_log_and_a_way_back() {
    let bench = Bench::new("pad");
    let mut session = bench.session();
    session.system = Box::new(Broken {
        inner: bench.computer.clone(),
        fail: |_| panic!("vymyslený pád u Eva"),
    });
    let summary = bench.set(session, &[HELP, EXTENSIONS]).unwrap();
    assert_eq!(
        kinds(&summary),
        [(EXTENSIONS, Kind::Failed), (HELP, Kind::Changed)]
    );
    let text = bench.log(&summary);
    assert!(
        text.contains("prerušila (vymyslený pád u <konto>)"),
        "{text}"
    );
    // zámok aj záznam na vrátenie sú v poriadku
    assert_eq!(bench.undo(bench.session()).title, "Hotovo");
    assert!(bench.computer.values().is_empty());
}

#[test]
fn undo_shows_first_and_leaves_foreign_changes() {
    let bench = Bench::new("vratenie");
    let plan = bench.plan();
    assert_eq!(plan.lines, ["Niet čo vrátiť."]);
    assert!(plan.rows.is_empty() && plan.confirm.is_none());

    bench
        .set(bench.session(), &[EDGE, HELP, EXTENSIONS])
        .unwrap();
    // starší prázdny záznam po násilne ukončenom programe nič nezakryje
    assert!(bench.data.records().claim(u64::MAX).unwrap());
    let foreign = State::Registry(Some(RegistryData::Dword(7)));
    let mut computer = bench.computer.clone();
    computer.write(&help_place(), &foreign).unwrap();
    let before = bench.computer.values();
    let plan = bench.plan();
    assert_eq!(plan.confirm, Some("Vrátiť zmeny"));
    assert_eq!(
        plan.lines,
        [
            "Vracia sa posledný beh z 22. 12. 2026 o 9:05.",
            "Vrátia sa 2 voľby: 1 v počítači, 1 v konte.",
            "Windows sa pri tom opýta na povolenie."
        ]
    );
    let shown: Vec<_> = plan.rows.iter().map(|r| (&*r.id, r.label)).collect();
    assert_eq!(
        shown,
        [
            (EXTENSIONS, "Vráti sa"),
            (HELP, "Ostáva tak"),
            (EDGE, "Vráti sa")
        ]
    );
    let (from, to) = (&plan.rows[0].changes[0].from, &plan.rows[0].changes[0].to);
    assert_eq!((&**from, &**to), ("zapnuté", "vypnuté"));
    assert_eq!(bench.computer.values(), before);

    let summary = bench.undo(bench.session());
    assert_eq!(summary.title, "Hotovo");
    assert_eq!(
        kinds(&summary),
        [
            (HELP, Kind::Kept),
            (EDGE, Kind::Changed),
            (EXTENSIONS, Kind::Changed)
        ]
    );
    assert_eq!(
        summary.lines[0],
        "Počet volieb – vrátené: 2, medzitým zmenené inak, ostáva tak: 1."
    );
    let text = bench.log(&summary);
    assert!(
        text.contains("medzitým to niekto zmenil na „7“, ZORA to nechá tak"),
        "{text}"
    );
    assert_eq!(bench.computer.values(), [(help_place(), foreign)]);
    assert_eq!(bench.plan().confirm, None);
}

#[test]
fn run_with_nothing_left_can_be_closed() {
    let bench = Bench::new("uzavretie");
    bench.set(bench.session(), &[EXTENSIONS]).unwrap();
    let place = Place::Explorer(ExplorerOption::ShowFileExtensions);
    let mut computer = bench.computer.clone();
    computer.write(&place, &State::Switch(false)).unwrap();
    let plan = bench.plan();
    assert_eq!(plan.confirm, Some("Uzavrieť beh"));
    assert_eq!(plan.rows[0].label, "Netreba vrátiť");
    assert_eq!(bench.undo(bench.session()).title, "Nevrátilo sa nič");
    assert_eq!(bench.plan().confirm, None);
}

#[test]
fn run_that_cannot_be_returned_is_explained_and_closed_by_the_user() {
    let bench = Bench::new("neda-sa");
    bench.set(bench.session(), &[HELP]).unwrap();
    bench.set(bench.session(), &[EXTENSIONS]).unwrap();
    let broken = || {
        let mut session = bench.session();
        session.system = Box::new(Broken {
            inner: bench.computer.clone(),
            fail: |_| Some(SystemError::Denied),
        });
        session
    };
    let summary = bench.undo(broken());
    assert_eq!(summary.title, "Nepodarilo sa");
    let note = "prípony súborov: Windows prístup odmietol; pôvodný stav bol „vypnuté“";
    assert_eq!(summary.rows[0].notes, [note]);
    assert!(summary.lines.last().unwrap().contains("keď tento uzavrieš"));
    assert_eq!(summary.close.len(), 2, "konto povolenie nepotrebuje");
    // Bez výslovného uzavretia ostáva na rade ten istý beh.
    assert_eq!(bench.plan().rows[0].id, EXTENSIONS);

    let summary = bench.close(broken());
    assert_eq!(summary.title, "Beh je uzavretý");
    assert_eq!(kinds(&summary), [(EXTENSIONS, Kind::Failed)]);
    assert!(summary.close.is_empty());
    let text = bench.log(&summary);
    assert!(text.contains("uzavretie posledného behu") && text.contains(note));
    assert_eq!(bench.plan().rows[0].id, HELP);

    // Neznámu voľbu odmietne skrytá časť, jej záznam sa bez povolenia neuzavrie.
    let records = bench.shared.records();
    let number = records.numbers().unwrap()[0];
    let mut record = records.load(number).unwrap();
    record.entries[0].setting = "pocitac.zrusena".to_owned();
    records.save(number, &record).unwrap();
    let summary = bench.undo(bench.session());
    assert!(summary.close.last().unwrap().contains("povolenie"));
    assert_eq!(bench.close(bench.refused()).title, "Nepodarilo sa");
    assert_eq!(bench.close(bench.session()).title, "Beh je uzavretý");
    assert_eq!(bench.plan().confirm, None);
}

/// Pôvodný stav sa človeku ukáže, do záznamu však názvy nepatria ani vtedy.
#[test]
fn original_name_that_did_not_return_stays_out_of_the_log() {
    let mut bench = Bench::new("neda-sa-nazov");
    bench.computer = Computer::with_names("Dielna-7", "POVODNA");
    bench
        .set_texts(bench.session(), &[(GROUP, Some("ZOR-22"))])
        .unwrap();
    let records = bench.shared.records();
    let number = records.numbers().unwrap()[0];
    let mut record = records.load(number).unwrap();
    record.entries[0].setting = "pocitac.zrusena".to_owned();
    records.save(number, &record).unwrap();
    let summary = bench.undo(bench.session());
    assert!(summary.rows[0].notes[0].ends_with("pôvodný stav bol „POVODNA“"));
    let text = bench.log(&summary);
    without_names(&text, &["Dielna-7", "POVODNA", "ZOR-22"]);
    assert!(text.contains("pôvodný stav bol „<skupina>“"), "{text}");
}

#[test]
fn service_that_did_not_start_makes_the_result_partial() {
    let bench = Bench::new("sluzba");
    let service = |start, running| {
        State::Service(ServiceState {
            start,
            running: Some(running),
        })
    };
    let change = Change {
        place: Place::Service("RemoteRegistry".to_owned()),
        original: service(ServiceStart::Manual, true),
        applied: service(ServiceStart::Disabled, false),
    };
    let mut record = Record::default();
    record.entries.push(Entry {
        setting: "pocitac.vzdialeny-register".to_owned(),
        changes: vec![change.clone()],
    });
    bench.shared.records().save(7, &record).unwrap();
    let mut session = bench.session();
    session.helper = Box::new(|| {
        let (window, mut link) = support::Wire::pair().unwrap();
        let result = UndoResult {
            setting: "pocitac.vzdialeny-register".to_owned(),
            change: change.clone(),
            report: UndoReport::NotStarted("dôvod".to_owned()),
        };
        for reply in [Reply::Ready, Reply::Undone(result), Reply::Finished] {
            send(&mut link, Duration::from_secs(5), &reply).unwrap();
        }
        // Okno ešte pošle žiadosť, spojenie preto musí ostať otvorené.
        std::thread::spawn(move || std::io::copy(&mut link, &mut std::io::sink()));
        Ok(Box::new(window))
    });
    let summary = bench.undo(session);
    assert_eq!(summary.title, "Hotovo iba čiastočne");
    assert!(summary.close.is_empty(), "niet čo uzavrieť");
    let row = &summary.rows[0];
    assert_eq!((row.kind, row.label), (Kind::Failed, "Vrátené čiastočne"));
    let name = "služba Vzdialený register";
    assert_eq!(
        (
            &*row.changes[0].name,
            &*row.changes[0].to,
            row.changes.len()
        ),
        (&*format!("{name}, spúšťanie"), "ručne", 1)
    );
    let note = format!("{name}, beh: nepodarilo sa ju spustiť (dôvod)");
    assert_eq!(row.notes, [note]);
}

#[test]
fn vanished_part_is_told_and_the_run_can_be_closed() {
    let mut bench = Bench::new("zmizlo");
    bench.computer = Computer::with_names("Dielna-7", "POVODNA");
    let typed = [(GROUP, Some("SKUPINA"))];
    bench.set_texts(bench.session(), &typed).unwrap();
    // Iný počítač: skupinu už nemá.
    bench.computer = Computer::default();
    let plan = bench.plan();
    assert_eq!(plan.confirm, Some("Uzavrieť beh"));
    assert_eq!(plan.rows[0].notes, ["pracovná skupina: nie je to tu"]);
    let summary = bench.undo(bench.session());
    assert_eq!(summary.title, "Nevrátilo sa nič");
    assert_eq!(kinds(&summary), [(GROUP, Kind::NotApplicable)]);
    assert_eq!(bench.plan().confirm, None);
}

#[test]
fn two_windows_never_work_at_once() {
    let bench = Bench::new("dve-okna");
    let first = zora_core::catalog::embedded().unwrap();
    let mut session = bench.session();
    // Kým prvé okno čaká na povolenie, druhé skúsi to isté.
    session.helper = Box::new(|| {
        let refused = set(
            bench.session(),
            &[&first.settings[0]],
            &[],
            &[],
            &bench.host(),
            &STOP,
            &|_| {},
        );
        assert!(refused.unwrap_err().contains("iné okno ZORY"));
        assert!(undo(bench.session(), false, &bench.host(), &|_| {}).is_err());
        Err(REFUSED.to_owned())
    });
    assert_eq!(bench.set(session, &[HELP]).unwrap().title, "Nepodarilo sa");

    let work = Work::default();
    let channel = Channel::new(|_| Ok(()));
    assert!(!work.keeps_open());
    let busy = work.begin(&channel).unwrap();
    assert!(work.keeps_open() && work.begin(&channel).is_err());
    drop(busy);
    assert!(!work.keeps_open() && work.begin(&channel).is_ok());
}

#[test]
fn every_result_has_its_words() {
    let bench = Bench::new("slova");
    let change = Change {
        place: help_place(),
        original: State::Registry(None),
        applied: State::Registry(Some(RegistryData::Dword(0))),
    };
    let failed = |restored| SetReport::Failed {
        reason: "dôvod".to_owned(),
        restored,
    };
    let why = || "dôvod".to_owned();
    for (report, label, reason) in [
        (SetReport::Changed(vec![change]), "Zmenené", None),
        (SetReport::AlreadySet, "Už bolo nastavené", None),
        (SetReport::NotApplicable(why()), "Netýka sa", Some("dôvod")),
        (
            SetReport::Unknown(why()),
            "Nedá sa zistiť",
            Some("dôvod; nič sa nezmenilo"),
        ),
        (
            failed(true),
            "Nepodarilo sa",
            Some("dôvod; všetko je ako predtým"),
        ),
        (
            failed(false),
            "Nepodarilo sa",
            Some("dôvod; pôvodný stav skús obnoviť cez „Vrátiť zmeny“"),
        ),
        (SetReport::Skipped(why()), "Vynechané", Some("dôvod")),
    ] {
        let changed = matches!(report, SetReport::Changed(_));
        let result = SetResult {
            setting: HELP.to_owned(),
            report,
            left_out: vec!["časť".to_owned()],
        };
        let row = set_finding(&result, bench.words());
        assert_eq!((row.label, row.reason.as_deref()), (label, reason));
        assert_eq!(row.changes.len(), usize::from(changed));
        assert_eq!(row.left_out, ["časť"]);
    }
}

/// Heslo, ktoré sa nikde nesmie objaviť. Sú v ňom aj znaky, ktoré JSON zapisuje inak. Číslice nie,
/// tie sú aj v názvoch dočasných priečinkov.
const TYPED: &str = "Kľúč\"Vymyslené\\Qxz";

/// Počítač so serverom, ktorý pozná jediné konto. Do chýb schválne dáva všetko, čo vie, okrem
/// hesla: to k chybe od Windows neprichádza.
struct Network {
    inner: Computer,
    drive: Drive,
    secret: Secret,
    broken: bool,
}

impl System for Network {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.inner.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.inner.read(place)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        let known: Vec<u16> = TYPED.encode_utf16().chain([0]).collect();
        let refuse = |why: &str| {
            let (path, user) = (&self.drive.path, self.drive.user.as_ref().unwrap());
            let server = String::from(path.server());
            let reason = format!("{why} {path}; {server}, 192.0.2.7: {user} a tajomstvo nie");
            Err(SystemError::Other(reason))
        };
        match (place, state) {
            (Place::NetworkLogin(_), State::NetworkLogin(Some(_)))
                if self.secret.units() != known =>
            {
                refuse("odmietol")
            }
            (Place::NetworkDrive(_), State::NetworkDrive(Some(_))) if self.broken => {
                refuse("nenašiel")
            }
            _ => self.inner.write(place, state),
        }
    }
}

const SHARE: &str = concat!(r"\\", r"192.0.2.7\Tajný adresár\Moje veci");
/// Čo z údajov o disku v zázname pre človeka byť nesmie.
const HIDDEN: [&str; 5] = ["192.0.2.7", "Tajný", "Moje veci", "Jano-NAS", "Malý"];

fn form(password: Password) -> Form {
    Form {
        letter: "Z".to_owned(),
        path: SHARE.to_owned(),
        user: r"Jano-NAS\Malý".to_owned(),
        password,
    }
}

impl Bench {
    fn connect(&self, typed: &str, broken: bool) -> Summary {
        self.progress.borrow_mut().clear();
        let mut session = self.session();
        let choices = [support::choice(DRIVE, None), support::choice(EDGE, None)];
        let mut settings = choose(&self.computer, &self.catalog, &choices).unwrap();
        let secret = Secret::new(typed).unwrap();
        let form = form(Password::Typed);
        let drive = fill(&self.computer, &mut settings, Some(&form), &secret).unwrap();
        session.system = Box::new(Network {
            inner: self.computer.clone(),
            drive: drive.unwrap(),
            secret,
            broken,
        });
        let settings: Vec<&Setting> = settings.iter().collect();
        let send = |message| self.progress.borrow_mut().push(message);
        set(session, &settings, &[], &[], &self.host(), &STOP, &send).unwrap()
    }

    /// Všetko, čo po behu ostalo alebo odišlo do okna: správy, súhrn, náhľad vrátenia, záznamy.
    fn traces(&self, summary: &Summary) -> String {
        let choices: Vec<Choice> = vec![support::choice(DRIVE, None)];
        let typed = form(Password::Typed);
        let shop = self.host().shop;
        let found = inspect(self.words(), &shop, &NO_APPS, choices, Some(&typed)).unwrap();
        let (progress, plan) = (self.progress.borrow(), self.plan());
        let mut traces = format!("{progress:?} {summary:?} {plan:?} {found:?} {typed:?}");
        for json in [
            serde_json::to_string(&*progress),
            serde_json::to_string(summary),
            serde_json::to_string(&plan),
            serde_json::to_string(&found),
        ] {
            traces += &json.unwrap();
        }
        let report = self.report(&self.session(), Ok(found), "Nešlo to.");
        for name in ["192.0.2.7", "adresar", "Eva"] {
            assert!(!report.contains(name), "v správe je {name}:\n{report}");
        }
        traces += &report;
        let mut folders = vec![
            self.data.0.clone(),
            self.shared.0.clone(),
            self.beside.0.clone(),
        ];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                traces += &path.display().to_string();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    traces += &fs::read_to_string(path).unwrap();
                }
            }
        }
        traces
    }
}

/// Heslo nie je v ničom, čo vzniklo, ani po častiach, ani zapísané ako JSON.
#[track_caller]
fn without_password(traces: &str) {
    assert!(traces.contains("192.0.2.7") && traces.contains("Koniec záznamu"));
    for part in ["Kľúč", "Vymyslené", "Qxz"] {
        assert!(!traces.contains(part), "heslo ostalo v:\n{traces}");
    }
}

#[test]
fn drive_is_connected_and_undone_without_a_trace_of_the_password() {
    let bench = Bench::new("disk");
    let summary = bench.connect(TYPED, false);
    assert_eq!(summary.title, "Hotovo", "{summary:?}");
    let row = summary.rows.iter().find(|row| row.id == DRIVE).unwrap();
    let changes = row.changes.iter().map(|c| (&*c.name, &*c.from, &*c.to));
    let changes: Vec<_> = changes.collect();
    let login = r"zapamätané, meno Jano-NAS\Malý";
    assert_eq!(
        changes,
        [
            ("údaje k serveru", "nezapamätané", login),
            ("disk Z", "nepripojený", SHARE)
        ]
    );
    let text = bench.log(&summary);
    without_names(&text, &HIDDEN);
    for part in [
        "    údaje k serveru: nezapamätané → zapamätané\r\n",
        "    disk Z: nepripojený → sieťový adresár\r\n",
    ] {
        assert!(text.contains(part), "chýba „{part}“:\n{text}");
    }
    without_password(&bench.traces(&summary));

    // Medzitým niekto údaje zmenil; v zázname je iba to, nie meno.
    let server = Place::NetworkLogin("192.0.2.7".to_owned().try_into().unwrap());
    let own = bench.computer.get(&server).unwrap();
    let foreign = State::NetworkLogin(Some(zora_core::drive::Login {
        user: "Cudzinec".to_owned().try_into().unwrap(),
        by_zora: false,
    }));
    bench.computer.put(server.clone(), foreign);
    let plan = bench.plan();
    let row = plan.rows.iter().find(|row| row.id == DRIVE).unwrap();
    let note = "údaje k serveru: medzitým to niekto zmenil na „zapamätané mimo ZORY“";
    assert!(row.notes[0].contains(note), "{plan:?}");
    bench.computer.put(server, own);

    let summary = bench.undo(bench.session());
    assert_eq!(summary.title, "Hotovo", "{summary:?}");
    let text = bench.log(&summary);
    without_names(&text, &HIDDEN);
    assert!(text.contains("    disk Z: sieťový adresár → nepripojený\r\n"));
    assert!(bench.computer.values().is_empty());
    without_password(&bench.traces(&summary));
}

#[test]
fn refused_drive_leaves_nothing_and_its_reason_no_names() {
    for (typed, broken) in [("Vymyslené Qxz", false), (TYPED, true)] {
        let bench = Bench::new(&format!("disk-chyba-{broken}"));
        let summary = bench.connect(typed, broken);
        assert_eq!(summary.title, "Hotovo iba čiastočne");
        assert_eq!(kinds(&summary)[0], (DRIVE, Kind::Failed));
        assert_eq!(summary.retry, [DRIVE]);
        let text = bench.log(&summary);
        without_names(&text, &HIDDEN);
        for part in [
            "<cesta v sieti>; <server>, <server>: <meno>",
            "všetko je ako predtým",
        ] {
            assert!(text.contains(part), "chýba „{part}“:\n{text}");
        }
        without_password(&bench.traces(&summary));
        let mut left = bench.computer.values().into_iter();
        assert!(left.all(|(place, _)| matches!(place, Place::Registry { .. })));
    }
}

/// Heslo smie prísť iba do jedného príkazu a posudzuje sa bez neho.
#[test]
fn password_has_a_single_way_in() {
    let types = MAIN.matches(": Secret").count() + MAIN.matches("<Secret>").count();
    assert_eq!(types, 1);
    let start = MAIN.find("fn apply(").unwrap();
    let header = &MAIN[start..][..MAIN[start..].find('{').unwrap()];
    assert!(header.contains("password: Secret"));
    for unsafe_setting in ["incognito(true)", "general_autofill_enabled(false)"] {
        assert!(MAIN.contains(unsafe_setting), "{unsafe_setting}");
    }
}
