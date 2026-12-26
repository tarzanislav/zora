//! Pred a po: rozdiely, hranice „bez merateľnej zmeny“, reštart, posunuté hodiny a cudzí súbor.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use zora_core::comparison::{Comparison, FILE, Moment, Row, Snapshot, Stored};

const GB: u64 = 1 << 30;
const MINUTE: u64 = 60 * 1000;
/// Meranie pred behom: počítač beží dve hodiny.
const START: Moment = Moment {
    time: 10_000 * MINUTE,
    uptime: 120 * MINUTE,
};

/// Priečinok konta, ktorý po skúške zmizne.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn snapshot(at: Moment, free: u64, startup: u32, services: u32) -> Snapshot {
    Snapshot {
        at,
        free: Some(free),
        startup: Some(startup),
        apps: Some(5),
        services: Some(services),
    }
}

fn before() -> Snapshot {
    snapshot(START, 100 * GB, 12, 130)
}

/// O toľkoto minút neskôr bez reštartu.
fn later(minutes: u64) -> Moment {
    Moment {
        time: START.time + minutes * MINUTE,
        uptime: START.uptime + minutes * MINUTE,
    }
}

/// O deň neskôr, toľkoto minút po reštarte.
fn restarted(uptime: u64) -> Moment {
    Moment {
        time: START.time + 24 * 60 * MINUTE,
        uptime: uptime * MINUTE,
    }
}

/// Hotový beh a stav po ňom.
fn done(after: Snapshot) -> Comparison {
    let mut last = Stored::begin(before(), None).last;
    last.finish(Snapshot {
        at: later(1),
        ..after
    });
    if after.at != later(1) {
        last.remeasure(after);
    }
    last
}

fn row(comparison: &Comparison, name: &str) -> Option<Row> {
    let mut rows = comparison.rows().into_iter();
    rows.find(|row| row.name.starts_with(name))
}

#[test]
fn disk_noise_is_never_a_result() {
    let disk = |after: u64, programs| {
        let mut last = done(snapshot(later(1), after, 12, 130));
        last.programs = programs;
        row(&last, "Voľné miesto").unwrap()
    };
    let tenth = GB / 10;
    for after in [100 * GB, 100 * GB + 4 * tenth, 100 * GB - 4 * tenth] {
        assert_eq!(disk(after, 0).difference, "bez merateľnej zmeny");
        assert!(disk(after, 1).meaning.contains("menej, než o koľko"));
    }
    let more = disk(101 * GB + 6 * tenth, 0);
    assert_eq!(
        (more.before.as_str(), more.after.as_str()),
        ("100,0 GB", "101,6 GB")
    );
    assert_eq!(more.difference, "o 1,6 GB viac");
    // Zhoršenie sa prizná a vysvetlí.
    let less = disk(98 * GB, 0);
    assert_eq!(less.difference, "o 2,0 GB menej");
    assert!(less.meaning.contains("aktualizácie") && !less.meaning.contains("programy"));
    assert!(
        disk(98 * GB, 2)
            .meaning
            .contains("zabrali ho pridané programy")
    );
    assert_eq!(disk(0, 0).after, "0,0 GB");
}

#[test]
fn exact_counts_are_compared_at_once() {
    let startup = |after| {
        let last = done(snapshot(later(1), 100 * GB, after, 130));
        let row = row(&last, "Programy po štarte").unwrap();
        (row.difference, row.meaning)
    };
    assert_eq!(startup(12).0, "bez zmeny");
    assert_eq!(startup(11).0, "o 1 menej");
    assert!(startup(11).1.starts_with("Od ďalšieho prihlásenia"));
    assert_eq!(startup(15).0, "o 3 viac");
    assert!(startup(15).1.contains("nový program"));
    let mut after = before();
    after.at = later(1);
    assert!(row(&done(after), "Aplikácie").is_none());
    after.apps = Some(2);
    assert_eq!(
        row(&done(after), "Aplikácie").unwrap().difference,
        "o 3 menej"
    );
}

/// Počet služieb závisí od toho, ako dlho počítač beží, a hneď po behu aj od samotného behu.
#[test]
fn services_wait_for_a_restart_and_a_settled_computer() {
    let look = |at, services| {
        let last = done(snapshot(at, 100 * GB, 12, services));
        let difference = row(&last, "Spustené služby").map(|row| row.difference);
        (difference, last.notes().concat())
    };
    let (none, note) = look(later(1), 90);
    assert!(none.is_none() && note.contains("až po reštarte"), "{note}");
    let (none, note) = look(restarted(9), 90);
    assert!(none.is_none() && note.contains("aspoň 10 minút"), "{note}");
    let same = "bez merateľnej zmeny";
    for (services, expected) in [
        (130, same),
        (121, same),
        (139, same),
        (120, "o 10 menej"),
        (140, "o 10 viac"),
    ] {
        let (found, note) = look(restarted(10), services);
        assert_eq!(found.as_deref(), Some(expected));
        assert!(!note.contains("eštart"), "{note}");
    }
    // Pred behom bol počítač zapnutý iba chvíľu.
    let early = Moment {
        uptime: 9 * MINUTE,
        ..START
    };
    let mut last = Stored::begin(snapshot(early, 100 * GB, 12, 130), None).last;
    last.finish(snapshot(restarted(30), 100 * GB, 12, 90));
    last.remeasure(snapshot(restarted(30), 100 * GB, 12, 90));
    assert!(row(&last, "Spustené služby").is_none());
    assert!(last.notes().concat().contains("iba chvíľu"));
}

/// O rýchlosti sa nesmie hovoriť nikdy inak, než že ju ZORA nemeria.
#[test]
fn speed_is_never_promised() {
    for after in [
        snapshot(restarted(60), 150 * GB, 0, 40),
        snapshot(later(1), GB, 40, 300),
    ] {
        let last = done(after);
        let notes = last.notes();
        assert!(notes.last().unwrap().starts_with("Rýchlosť ZORA nemeria"));
        let rows = last.rows().into_iter().map(|row| row.line() + row.meaning);
        let text: String = rows.collect();
        assert!(
            !text.contains("rýchlejš") && !text.contains("zrýchl"),
            "{text}"
        );
    }
}

#[test]
fn unknown_numbers_are_left_out() {
    let mut last = done(Snapshot {
        at: later(1),
        ..Snapshot::default()
    });
    assert!(last.rows().is_empty());
    assert!(last.notes()[0].contains("zistiť nedá"));
    last.undo();
    assert!(last.rows().is_empty() && last.is_due(later(1)));
}

#[test]
fn restart_is_recognised_by_uptime_not_by_the_clock() {
    let last = done(snapshot(later(1), 100 * GB, 12, 130));
    let at = |time: u64, uptime: u64| Moment {
        time: time * MINUTE,
        uptime: uptime * MINUTE,
    };
    let start = START.time / MINUTE;
    for (now, due, why) in [
        (later(500), false, "beží ďalej"),
        (
            at(start + 100, 50),
            true,
            "beží kratšie než predtým, teda reštart",
        ),
        // Posun hodín dopredu nie je reštart: inak by si ZORA pripísala zmenu, ktorú nespravila.
        (
            at(start + 5000, 300),
            false,
            "hodiny ďaleko dopredu, ale beží ďalej",
        ),
        (at(start + 60, 130), false, "hodiny o necelú hodinu dopredu"),
        (
            at(start - 9000, 130),
            false,
            "hodiny dozadu, ale beží ďalej",
        ),
        (
            at(start - 9000, 3),
            true,
            "hodiny dozadu a kratší beh, teda reštart",
        ),
        (at(0, 0), true, "vybitá batéria hodín aj reštart"),
        (at(0, 200), false, "hodiny od začiatku, ale beží ďalej"),
    ] {
        assert_eq!(last.is_due(now), due, "{why}");
    }
}

#[test]
fn an_older_comparison_is_not_disturbed_by_a_clock_jump() {
    // Hotové porovnanie, potom niekto posunie hodiny o desať dní dopredu bez reštartu.
    let last = done(snapshot(later(1), 100 * GB, 12, 130));
    let ahead = Moment {
        time: START.time + 10 * 24 * 60 * MINUTE,
        uptime: START.uptime + 5 * MINUTE,
    };
    assert!(!last.is_due(ahead), "posun hodín nepýta nové meranie");
    assert!(!last.is_after_restart(), "posun hodín nie je reštart");
    // Až skutočný reštart (kratší beh) porovnanie doplní.
    let mut last = last;
    assert!(last.is_due(restarted(1)));
    last.remeasure(snapshot(restarted(1), 100 * GB, 9, 90));
    assert!(last.is_after_restart());
}

#[test]
fn result_is_measured_until_the_computer_settles_and_then_stays() {
    let mut last = done(snapshot(later(1), 100 * GB, 12, 130));
    assert!(!last.is_after_restart() && last.is_due(restarted(1)));
    last.remeasure(snapshot(restarted(1), 100 * GB, 9, 90));
    assert!(last.is_after_restart());
    assert!(!last.is_due(restarted(9)) && last.is_due(restarted(10)));
    last.remeasure(snapshot(restarted(10), 100 * GB, 9, 110));
    let next_day = Moment {
        time: restarted(0).time + 24 * 60 * MINUTE,
        uptime: 20 * MINUTE,
    };
    assert!(!last.is_due(next_day));
    // Vrátenie čaká na ďalší reštart, ten predošlý sa neráta.
    last.undo();
    last.finish(snapshot(restarted(15), 100 * GB, 12, 130));
    // Posun o deň dopredu (čas od štartu rastie ďalej) nie je reštart; prezradí ho až kratší beh.
    assert!(!last.is_after_restart() && !last.is_due(next_day) && last.is_due(restarted(2)));
    assert!(last.notes()[0].contains("vracali"));
}

#[test]
fn only_the_last_comparison_and_the_start_before_it_are_kept() {
    let folder = TestFolder::new("pred-a-po");
    assert_eq!(Stored::read(&folder.0), None);
    let mut first = Stored::begin(before(), None);
    first.last.finish(snapshot(later(1), 100 * GB, 9, 130));
    let second = Stored::begin(snapshot(later(5), 90 * GB, 9, 130), Some(&first));
    let mut third = Stored::begin(snapshot(later(9), 80 * GB, 7, 130), Some(&second));
    assert_eq!(second.earlier, Some(before()));
    assert_eq!(third.earlier, Some(second.last.before));
    third.last.finish(snapshot(later(10), 80 * GB, 6, 130));
    let since = third.last.rows_since(&second.last.before);
    assert_eq!(since[0].difference, "o 10,0 GB menej");
    Stored::write(&folder.0, Some(&third)).unwrap();
    assert_eq!(Stored::read(&folder.0), Some(third));
    assert!(fs::metadata(folder.0.join(FILE)).unwrap().len() < 1500);
    Stored::write(&folder.0, None).unwrap();
    Stored::write(&folder.0, None).unwrap();
    assert_eq!(Stored::read(&folder.0), None);
}

#[test]
fn damaged_and_foreign_files_are_ignored() {
    let folder = TestFolder::new("pred-a-po-zly");
    let mut stored = Stored::begin(before(), Some(&Stored::begin(before(), None)));
    stored.last.finish(snapshot(later(1), 100 * GB, 9, 130));
    Stored::write(&folder.0, Some(&stored)).unwrap();
    let path = folder.0.join(FILE);
    let good = fs::read_to_string(&path).unwrap();
    let read = |text: &str| {
        fs::write(&path, text).unwrap();
        Stored::read(&folder.0)
    };
    assert_eq!(read(&good), Some(stored));
    for (from, to) in [
        ("\"format\": 1", "\"format\": 2"),
        ("\"format\": 1,", ""),
        ("\"format\": 1", "\"format\": 1, \"navyse\": 0"),
        ("\"startup\": 12", "\"startup\": -1"),
        ("\"startup\": 12", "\"startup\": 4000000000"),
        ("\"startup\": 12", "\"startup\": \"12\""),
        ("\"free\": 107374182400", "\"free\": 18446744073709551615"),
        ("\"free\": 107374182400", "\"free\": 1e300"),
    ] {
        assert!(good.contains(from), "{from}");
        assert_eq!(read(&good.replace(from, to)), None, "{to}");
    }
    for length in 0..good.trim_end().len() {
        assert_eq!(read(&good[..length]), None);
    }
    assert_eq!(read(&(good.clone() + &" ".repeat(9000))), None);
    fs::write(&path, [0xff, 0xfe, 0, 1]).unwrap();
    assert_eq!(Stored::read(&folder.0), None);
    // Nezmyselný, ale dovolený čas nesmie nič zhodiť.
    let strange = good.replace(&START.time.to_string(), &u64::MAX.to_string());
    let strange = read(&strange).unwrap().last;
    let _ = (strange.rows(), strange.notes(), strange.is_due(START));
}
