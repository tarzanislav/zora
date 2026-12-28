//! Súbor Dohľadu, spájanie opakovaní a pamäť do ďalšieho spustenia.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::time::Duration;

use zora_core::comparison::Moment;
use zora_watch::files::Slow;
use zora_watch::flood::Flood;
use zora_watch::memory::{FILE, Memory};
use zora_watch::output::{Output, Weight, lasted};
use zora_watch::snapshot::{Area, Fact, Facts, Snapshot};

use crate::TestFolder;

const AT: Moment = Moment {
    time: 1_798_472_165_123,
    uptime: 7_200_000,
};

#[test]
fn columns_are_fixed_and_both_places_have_the_same() {
    let test = TestFolder::new("stlpce");
    let (main, copy) = (test.0.join("a"), test.0.join("b"));
    let second = File::create(&copy).unwrap();
    let slow = Slow::start(move || Some(second));
    let mut out = Output::new(Some(File::create(&main).unwrap()), Some(slow));
    out.head("hlavička");
    out.line(AT, "proces", "nový", "x.exe", Weight::Plain);
    out.settle(AT.uptime + 5000);
    out.end(AT);
    let text = fs::read_to_string(&main).unwrap();
    assert_eq!(
        text,
        "hlavička\r\n    7200000  2026-12-28 15:36:05.123  proces   nový      x.exe\r\n    7200000  \
         2026-12-28 15:36:05.123  dohľad   koniec    Koniec Dohľadu.\r\n"
    );
    assert_eq!(fs::read_to_string(&copy).unwrap(), text);
}

#[test]
fn full_file_keeps_room_for_what_matters_and_never_passes_the_limit() {
    let test = TestFolder::new("plny");
    let path = test.0.join("a");
    let limit = 64 * 1024;
    let mut out = Output::with_limit(Some(File::create(&path).unwrap()), None, limit);
    for number in 0..5000 {
        out.line(
            AT,
            "windows",
            "udalosť",
            &format!("bežná {number}"),
            Weight::Plain,
        );
    }
    out.line(AT, "proces", "koniec", "ZORA skončila", Weight::Vital);
    for number in 0..5000 {
        out.line(
            AT,
            "windows",
            "CHYBA",
            &format!("dôležitá {number}"),
            Weight::Vital,
        );
    }
    out.end(AT);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.len() < limit + 200, "{}", text.len());
    assert_eq!(text.matches("Súbor je plný").count(), 1);
    assert!(text.contains("ZORA skončila"));
}

#[test]
fn slow_place_that_fails_holds_nobody() {
    let slow = Slow::start(|| {
        std::thread::sleep(Duration::from_millis(50));
        None
    });
    for _ in 0..100 {
        slow.send("riadok".to_owned(), true);
    }
    slow.finish(Duration::from_secs(5));
}

#[test]
fn same_lines_are_counted_and_every_source_has_a_limit() {
    let mut flood = Flood::default();
    let written = (0..100)
        .filter(|_| flood.allows("windows", "A 1", 0))
        .count();
    assert_eq!(written, 5);
    // Iný riadok toho istého zdroja sa ešte zmestí, iný zdroj má vlastné počítadlo.
    assert!(flood.allows("windows", "A 2", 1000) && flood.allows("proces", "A 1", 1000));
    assert_eq!(flood.skipped(59_999, false), []);
    let skipped = flood.skipped(60_000, false);
    assert_eq!(skipped.len(), 1);
    assert_eq!((skipped[0].what.as_str(), skipped[0].times), ("A 1", 95));
    assert!(flood.allows("windows", "A 1", 60_001));

    // Dôležité riadky majú vlastný strop: bežné ich nevytlačia a rôzne texty nie sú opakovanie.
    let mut flood = Flood::default();
    let _ = (0..1000)
        .filter(|n| flood.allows("windows", &n.to_string(), 0))
        .count();
    let mut errors = |count: u32| {
        let lines = (0..count).map(|n| format!("7000: služba {n}"));
        lines
            .filter(|line| flood.allows_vital("windows", line, 0))
            .count()
    };
    assert_eq!(errors(300), 300);
    assert_eq!(errors(5000), 700);

    let mut flood = Flood::default();
    let written = (0..1000)
        .filter(|n| flood.allows("windows", &n.to_string(), 0))
        .count();
    assert_eq!(written, 200);
    let skipped = flood.skipped(1, true);
    assert_eq!((skipped.len(), skipped[0].times), (1, 800));
}

#[test]
fn memory_is_strict_and_forgets_exact_states() {
    let test = TestFolder::new("pamat");
    let facts = Facts::from([("x".to_owned(), Fact::new("služba x", "ručne"))]);
    let snapshot = Snapshot(BTreeMap::from([(Area::Services, facts)]));
    let records = BTreeMap::from([("System".to_owned(), 7)]);
    let memory = Memory::new(AT, true, records, snapshot);
    assert_eq!(Memory::read(&test.0), Ok(None));
    memory.save(&test.0).unwrap();
    assert_eq!(Memory::read(&test.0), Ok(Some(memory)));
    let path = test.0.join(FILE);
    let good = fs::read_to_string(&path).unwrap();
    for bad in [
        String::new(),
        "x".to_owned(),
        good.replace("\"format\":1", "\"format\":2"),
        good.replace("\"finished\"", "\"navyse\":1,\"finished\""),
    ] {
        fs::write(&path, bad).unwrap();
        assert!(Memory::read(&test.0).is_err());
    }
}

#[test]
fn durations_are_for_people() {
    let shown = [900, 12_345, 600_000, 7_260_000].map(lasted);
    assert_eq!(shown, ["0,9 s", "12 s", "10 min", "2 h 1 min"]);
}
