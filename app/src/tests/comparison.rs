//! Pred a po na počítači v pamäti: kedy sa meria, kedy zapisuje a čo o tom povie súhrn, záznam a správa.

use std::cell::Cell;
use std::path::PathBuf;

use zora_core::comparison::{FILE, Moment, Snapshot, Stored};

use super::*;
use crate::comparison::{Meter, View, look};
use crate::run::{lock, uninstall};

const GB: u64 = 1 << 30;
const MINUTE: u64 = 60 * 1000;

thread_local! {
    /// Čo by na počítači zmerala ZORA. Každá skúška má vlastné vlákno.
    static NOW: Cell<Snapshot> = const { Cell::new(START) };
    static MEASURED: Cell<u32> = const { Cell::new(0) };
}

/// Počítač beží hodinu.
const START: Snapshot = Snapshot {
    at: Moment {
        time: 1_000 * MINUTE,
        uptime: 60 * MINUTE,
    },
    free: Some(100 * GB),
    startup: Some(12),
    apps: None,
    services: Some(130),
};

pub const METER: Meter = Meter {
    now: || NOW.get().at,
    measure: |_| {
        MEASURED.set(MEASURED.get() + 1);
        NOW.get()
    },
};

/// Prejde toľkoto minút a stav sa zmení.
fn later(minutes: u64, change: impl FnOnce(&mut Snapshot)) {
    let mut now = NOW.get();
    now.at.time += minutes * MINUTE;
    now.at.uptime += minutes * MINUTE;
    change(&mut now);
    NOW.set(now);
}

/// Počítač sa reštartuje a potom beží toľkoto minút.
fn restarted(minutes: u64) {
    later(minutes + 1, |now| now.at.uptime = minutes * MINUTE);
}

fn file(bench: &Bench) -> PathBuf {
    bench.data.0.join(FILE)
}

fn stored(bench: &Bench) -> Stored {
    Stored::read(&bench.data.0).unwrap()
}

fn text(view: &View) -> String {
    view.lines().join("\n")
}

/// Beh, počas ktorého ubudnú tri programy po štarte.
fn run(bench: &Bench, id: &str) -> Summary {
    let setting = bench.catalog.iter().find(|s| s.id == id).unwrap();
    let send = |message| {
        if let Progress::Started { .. } = message {
            assert!(stored(bench).last.after.is_none(), "zapísané pred zmenou");
            later(2, |now| now.startup = now.startup.map(|n| n - 3));
        }
    };
    let host = bench.host();
    set(bench.session(), &[setting], &[], &[], &host, &STOP, &send).unwrap()
}

#[test]
fn run_shows_what_changed_in_the_summary_log_and_report() {
    let bench = Bench::new("pred-a-po");
    let summary = run(&bench, EXTENSIONS);
    let view = summary.comparison.as_ref().unwrap();
    let json = serde_json::to_value(&summary).unwrap();
    assert_eq!(json["comparison"]["rows"][1]["before"], "12");
    assert_eq!(json["comparison"]["rows"][1]["after"], "9");
    assert_eq!(json["comparison"]["rows"][1]["difference"], "o 3 menej");
    assert!(json["comparison"]["earlier"].is_null() && view.news.is_none());
    let log = bench.log(&summary);
    let report = bench.report(&bench.session(), Ok(Vec::new()), "");
    for text in [&log, &report] {
        for line in view.lines() {
            assert!(text.contains(&format!("\r\n{line}\r\n")), "{line}\n{text}");
        }
    }
    // Koniec záznamu ostal samostatný, správa z neho berie, ako beh dopadol.
    assert!(log.contains("\r\n\r\nHotovo\r\nPočet volieb"), "{log}");
    let size = fs::metadata(file(&bench)).unwrap().len();
    assert!(size < 1500, "{size}");
    // Pred behom a po ňom, viac nie.
    assert_eq!(MEASURED.get(), 2);
}

#[test]
fn run_without_a_change_keeps_the_last_comparison() {
    let bench = Bench::new("pred-a-po-nic");
    assert!(run(&bench, EXTENSIONS).comparison.is_some());
    let before = fs::read(file(&bench)).unwrap();
    let summary = bench.set(bench.session(), &[EXTENSIONS, ZONE]).unwrap();
    assert!(summary.comparison.is_none());
    assert_eq!(fs::read(file(&bench)).unwrap(), before);
    // Odmietnuté povolenie tiež nič nezmenilo.
    let summary = bench.set(bench.refused(), &[HELP]).unwrap();
    assert!(summary.comparison.is_none());
    assert_eq!(fs::read(file(&bench)).unwrap(), before);

    let empty = Bench::new("pred-a-po-nikdy");
    empty.set(empty.refused(), &[HELP]).unwrap();
    assert!(!file(&empty).exists() && look(&empty.host()).is_none());
    let report = empty.report(&empty.session(), Ok(Vec::new()), "");
    assert!(report.contains("===== Porovnanie pred a po =====\r\nzatiaľ nie je\r\n"));
}

#[test]
fn second_run_keeps_the_start_of_the_first() {
    let bench = Bench::new("pred-a-po-dva");
    run(&bench, EXTENSIONS);
    let summary = run(&bench, HELP);
    let json = serde_json::to_value(summary.comparison.unwrap()).unwrap();
    assert_eq!(json["rows"][1]["difference"], "o 3 menej");
    assert_eq!(json["earlier"][1][1]["difference"], "o 6 menej");
    assert_eq!(stored(&bench).earlier.unwrap().at, START.at);
}

#[test]
fn restart_completes_the_comparison_once_and_quietly() {
    let bench = Bench::new("pred-a-po-restart");
    run(&bench, HELP);
    let host = bench.host();
    let view = look(&host).unwrap();
    assert!(view.news.is_none() && text(&view).contains("až po reštarte"));
    assert_eq!(MEASURED.get(), 2);

    // Hneď po štarte sa ešte služby neporovnávajú, neskôr sa doplnia.
    restarted(2);
    later(0, |now| now.services = Some(90));
    let view = look(&host).unwrap();
    assert!(view.news.unwrap().contains("reštartoval"));
    assert!(text(&view).contains("aspoň 10 minút") && !text(&view).contains("130 →"));
    assert!(look(&host).unwrap().news.is_none());
    later(20, |now| now.services = Some(118));
    let view = look(&host).unwrap();
    assert!(view.news.is_none());
    assert!(
        text(&view).contains("Spustené služby: 130 → 118 (o 12 menej)"),
        "{}",
        text(&view)
    );
    assert_eq!(MEASURED.get(), 4);

    // Hotový výsledok sa už nemení, ani po ďalšom reštarte.
    let done = stored(&bench);
    restarted(60);
    later(0, |now| now.startup = Some(50));
    assert!(look(&host).unwrap().news.is_none());
    assert_eq!((stored(&bench), MEASURED.get()), (done, 4));
}

#[test]
fn interrupted_run_is_told_and_leaves_no_false_result() {
    let bench = Bench::new("pred-a-po-vypadok");
    // Program zanikol uprostred: na disku je iba stav pred zmenou.
    let begun = Stored::begin(START, None);
    fs::create_dir_all(&bench.data.0).unwrap();
    Stored::write(&bench.data.0, Some(&begun)).unwrap();
    later(5, |now| now.startup = Some(10));
    let host = bench.host();
    // Kým pracuje iné okno, súbor je jeho.
    let working = lock(&host).unwrap();
    assert!(look(&host).is_none());
    assert_eq!(stored(&bench), begun);
    drop(working);
    let view = look(&host).unwrap();
    assert!(view.news.unwrap().contains("nedokončila"));
    assert!(text(&view).contains("Programy po štarte: 12 → 10"));
    assert!(text(&view).contains("nedokončila"));
    // Reštart uprostred sa od neho líši iba tým, že sa dajú porovnať aj služby.
    Stored::write(&bench.data.0, Some(&begun)).unwrap();
    restarted(30);
    let view = look(&host).unwrap();
    assert!(view.news.unwrap().contains("reštartoval"));
    assert!(text(&view).contains("Spustené služby: 130 → 130"));
}

#[test]
fn undo_keeps_the_comparison_and_says_so() {
    let bench = Bench::new("pred-a-po-vratenie");
    run(&bench, EXTENSIONS);
    later(1, |now| now.startup = Some(12));
    let summary = bench.undo(bench.session());
    let view = summary.comparison.unwrap();
    assert!(text(&view).contains("Programy po štarte: 12 → 12 (bez zmeny)"));
    assert!(text(&view).contains("„Po“ je stav po vrátení"));
    let kept = stored(&bench);
    assert_eq!(kept.last.before.at, START.at);
    // Druhé vrátenie nemá čo robiť a nezmení nič.
    assert!(bench.undo(bench.session()).comparison.is_none());
    assert_eq!(stored(&bench), kept);
}

#[test]
fn programs_and_apps_explain_the_numbers() {
    let bench = Bench::new("pred-a-po-programy");
    let programs: Vec<&Program> = bench.programs.iter().take(1).collect();
    let apps: Vec<&App> = bench.apps.iter().take(1).collect();
    let send = |message| {
        if matches!(message, Progress::Done { .. }) {
            later(1, |now| now.free = now.free.map(|free| free - 2 * GB));
        }
    };
    let host = bench.host();
    let owned = bench.apps.iter();
    let owned = owned.filter(|app| host.cleanup.packages.find(&app.family).unwrap().is_some());
    let owned = owned.count();
    let summary = set(bench.session(), &[], &programs, &apps, &host, &STOP, &send);
    let view = summary.unwrap().comparison.unwrap();
    let text = text(&view);
    assert!(text.contains("zabrali ho pridané programy"), "{text}");
    let line = format!(
        "Aplikácie z upratovania: {owned} → {} (o 1 menej)",
        owned - 1
    );
    assert!(text.contains(&line), "{text}");
    // Mená programov a aplikácií v súbore nie sú.
    let file = fs::read_to_string(file(&bench)).unwrap();
    assert!(!file.contains(&programs[0].name) && !file.contains(&apps[0].family));
    let removed = uninstall(bench.session(), &host, &|_| {}).unwrap();
    assert!(
        !removed
            .comparison
            .unwrap()
            .lines()
            .concat()
            .contains("pridané programy")
    );
}

/// S právami správcu sa do konta nezapisuje a aplikácie ani programy konta sa nečítajú.
#[test]
fn run_without_the_account_folder_only_compares() {
    let bench = Bench::new("pred-a-po-spravca");
    let host = Host {
        data: None,
        ..bench.host()
    };
    let setting = bench.catalog.iter().find(|s| s.id == HELP).unwrap();
    let done = set(bench.session(), &[setting], &[], &[], &host, &STOP, &|_| {}).unwrap();
    let short: Vec<String> = done.comparison.unwrap().short().collect();
    assert!(short[0].starts_with("Pred a po – Voľné miesto na disku s Windows: 100,0 GB → "));
    assert!(short.iter().all(|line| !line.contains("Aplikácie")));
    assert!(!file(&bench).exists());
}

#[test]
fn strange_file_is_ignored_and_replaced() {
    let bench = Bench::new("pred-a-po-cudzi");
    fs::create_dir_all(&bench.data.0).unwrap();
    for bad in ["", "{", "[1]", "null", "\u{0}\u{1}"] {
        fs::write(file(&bench), bad).unwrap();
        assert!(look(&bench.host()).is_none(), "{bad:?}");
    }
    run(&bench, EXTENSIONS);
    assert!(stored(&bench).earlier.is_none());
    // Priečinok na jeho mieste behu neprekáža.
    fs::remove_file(file(&bench)).unwrap();
    fs::create_dir(file(&bench)).unwrap();
    let summary = bench.set(bench.session(), &[HELP]).unwrap();
    assert!(summary.comparison.is_some());
    assert!(look(&bench.host()).is_none());
}
