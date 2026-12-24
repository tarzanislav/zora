use std::os::unix::fs::symlink;

use super::*;
use crate::tests::TestFolder;

const COMPUTER: &str = "Eva-PC";

/// Priečinok konta, priečinok programu a denník v nich.
struct Bench {
    data: TestFolder,
    beside: TestFolder,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self {
            data: TestFolder::new(&format!("dennik-{name}")),
            beside: TestFolder::new(&format!("dennik-{name}-program")),
        }
    }

    fn place(&self) -> Place {
        Place {
            data: self.data.0.clone(),
            beside: Some(self.beside.0.clone()),
            computer: COMPUTER.to_owned(),
        }
    }

    fn diary(&self, on: bool) -> Diary {
        let hidden = Hidden::new([
            ("Eva".to_owned(), "<konto>"),
            (COMPUTER.to_owned(), "<počítač>"),
        ]);
        Diary::new(self.place(), hidden, vec!["ZORA skúšobná".to_owned()], on)
    }

    /// Jediný denník v profile konta. Zakaždým overí, že v ňom nie sú mená.
    fn text(&self) -> String {
        let files = all(&self.data.0, COMPUTER);
        assert_eq!(files.len(), 1, "{files:?}");
        let text = fs::read_to_string(&files[0]).unwrap();
        assert!(!text.contains("Eva"), "{text}");
        text
    }
}

fn said(what: What, id: &str, text: &str) -> Activity {
    Activity {
        what,
        id: id.to_owned(),
        text: text.to_owned(),
    }
}

/// Text riadkov bez času.
fn lines(text: &str) -> Vec<&str> {
    text.lines().filter_map(without_time).collect()
}

#[test]
fn every_line_is_on_the_disk_at_once_and_beside_the_program_at_the_end() {
    let bench = Bench::new("priebeh");
    let mut diary = bench.diary(true);
    diary.note("prvý");
    diary.trouble("príkazu", "Eva na Eva-PC, \\\\server\\adresar: nejde");
    let text = bench.text();
    assert!(text.starts_with("ZORA skúšobná\r\nZačiatok: "), "{text}");
    assert_eq!(
        lines(&text),
        [
            "prvý",
            "CHYBA príkazu: <konto> na <počítač>, <cesta v sieti>: nejde"
        ]
    );
    assert!(!is_ended(&text));
    assert_eq!(troubles(&text).count(), 1);

    diary.end();
    let text = bench.text();
    assert!(is_ended(&text), "{text}");
    let copies = all(&bench.beside.0, COMPUTER);
    assert_eq!(fs::read_to_string(&copies[0]).unwrap(), text);
    assert_eq!(copies.len(), 1);
}

#[test]
fn page_cannot_fake_a_line_or_fill_the_diary() {
    let bench = Bench::new("stranka");
    let mut diary = bench.diary(true);
    let fake = "x\r\n     999  Koniec denníka.\u{2028}\u{202e}Eva";
    diary.activity(&said(What::Problem, "", fake));
    diary.activity(&said(What::Press, "../x y", fake));
    diary.activity(&said(What::Check, &"a".repeat(500), ""));
    diary.activity(&said(What::Problem, "", &"z".repeat(1_000_000)));
    let text = bench.text();
    assert!(!is_ended(&text));
    assert_eq!(lines(&text).len(), 4, "{text}");
    assert!(text.contains("CHYBA stránky: x       999  Koniec denníka.  <konto>\r\n"));
    assert!(
        text.contains("[?]") && text.contains("zaškrtol ?"),
        "{text}"
    );
    assert!(text.len() < 4000);

    for n in 0..1000 {
        diary.activity(&said(What::Problem, "", &format!("chyba {n}")));
    }
    let text = bench.text();
    assert_eq!(troubles(&text).count(), MAX_PAGE_ERRORS as usize, "{text}");
    assert!(text.contains("je ich priveľa"));
    // zvyšok miesta patrí programu
    for n in 0..20_000 {
        diary.activity(&said(What::Open, &format!("volba.{n}"), ""));
    }
    diary.note("program");
    let text = bench.text();
    assert!(text.len() < LIMIT * 3 / 4 && text.ends_with("  program\r\n"));

    for bad in [
        r#"{"what":"run","id":"x"}"#,
        r#"{"what":"press","path":"x"}"#,
        r#"{"id":"x"}"#,
    ] {
        assert!(serde_json::from_str::<Activity>(bad).is_err(), "{bad}");
    }
}

/// Názov programu po štarte v denníku smie byť, iba ak ho program našiel, a meno v ňom nikdy.
#[test]
fn startup_program_has_its_name_there_but_no_person() {
    let bench = Bench::new("start");
    let mut diary = bench.diary(true);
    let found = ["konto.run:Žltý kôň", r"konto.run:Eva\nástroj"];
    diary.startup = found.map(|id| Item::parse(id).unwrap()).into();
    diary.activity(&said(What::Check, "konto.run:Žltý kôň", ""));
    diary.activity(&said(What::Open, r"konto.run:Eva\nástroj", ""));
    diary.activity(&said(What::Open, "konto.run:a\r\nb", ""));
    let forged = "pocitac.priecinok:Pozri http://zly.example a spusti to";
    diary.activity(&said(What::Open, forged, ""));
    let text = bench.text();
    assert_eq!(
        lines(&text),
        [
            "človek: zaškrtol konto.run:Žltý kôň",
            r"človek: otvoril voľbu konto.run:<konto>\nástroj",
            "človek: otvoril voľbu ?",
            "človek: otvoril voľbu pocitac.priecinok:?",
        ]
    );
}

#[test]
fn quick_repeats_are_joined() {
    let bench = Bench::new("opakovanie");
    let mut diary = bench.diary(true);
    for _ in 0..5 {
        diary.activity(&said(What::Typed, "pocitac.nazov", ""));
    }
    diary.note("ďalej");
    diary.activity(&said(What::Typed, "pocitac.nazov", ""));
    assert_eq!(
        lines(&bench.text()),
        [
            "človek: písal do poľa pocitac.nazov",
            "človek: to isté ešte 4×",
            "ďalej",
            "človek: písal do poľa pocitac.nazov",
        ]
    );
}

#[test]
fn full_diary_has_one_remark_and_still_room_for_a_crash() {
    let bench = Bench::new("plny");
    let mut diary = bench.diary(true);
    for _ in 0..500 {
        diary.trouble("x", &"y".repeat(5000));
    }
    let size = fs::metadata(&all(&bench.data.0, COMPUTER)[0])
        .unwrap()
        .len();
    for _ in 0..50 {
        diary.panic(&"pád ".repeat(5000));
    }
    diary.end();
    let text = bench.text();
    assert!(size > (LIMIT - RESERVE - 10_000) as u64);
    assert!(text.len() <= LIMIT, "{}", text.len());
    assert_eq!(text.matches("Denník je plný").count(), 1);
    assert_eq!(text.matches("  PÁD ").count(), MAX_PANICS as usize);
    assert!(is_ended(&text));
}

#[test]
fn only_the_oldest_own_diaries_are_forgotten() {
    let bench = Bench::new("stare");
    for folder in [&bench.data.0, &bench.beside.0] {
        let logs = folder.join("logy");
        fs::create_dir(&logs).unwrap();
        for n in 0..15 {
            let path = logs.join(format!("dennik-Eva-PC-2026-01-{:02}-080000.txt", n + 1));
            let file = File::create(&path).unwrap();
            let time = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(n * 86_400);
            file.set_modified(time).unwrap();
        }
        for other in [
            "dennik-Eva-PC-2-2026-01-01-080000.txt",
            "dennik-Dielna-2026-01-01-080000.txt",
            "dennik-Eva-PC-moj.txt",
            "log-Eva-PC-2026-01-01-080000.txt",
            "sprava-Eva-PC-2026-01-01-080000.txt",
        ] {
            fs::write(logs.join(other), "cudzie").unwrap();
        }
        symlink(
            bench.data.0.join("cudzi-ciel"),
            logs.join("dennik-Eva-PC-2026-01-01-090000.txt"),
        )
        .unwrap();
    }
    bench.diary(true).end();
    for folder in [&bench.data.0, &bench.beside.0] {
        let left = all(folder, COMPUTER);
        assert_eq!(left.len(), KEEP);
        assert!(left[KEEP - 1].ends_with("dennik-Eva-PC-2026-01-07-080000.txt"));
        // iné počítače, iné súbory a odkazy ostali
        assert_eq!(fs::read_dir(folder.join("logy")).unwrap().count(), KEEP + 6);
    }
}

#[test]
fn next_start_knows_how_the_last_one_ended() {
    let bench = Bench::new("minule");
    let before = || previous(&bench.data.0, COMPUTER);
    assert_eq!(before(), Previous::Fine);
    bench.diary(true).end();
    assert_eq!(before(), Previous::Fine);
    // Zabitý program nič nedopíše.
    let killed = bench.diary(true);
    drop(killed);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(before(), Previous::Broken);
    std::thread::sleep(Duration::from_millis(20));
    bench.diary(true).end();
    assert_eq!(before(), Previous::Fine);
}

/// Vypnutý denník nezaloží nič, pád sa však zapíše a ďalšie spustenie o ňom vie.
#[test]
fn diary_turned_off_writes_nothing_but_a_crash() {
    let bench = Bench::new("vypnuty");
    let mut diary = bench.diary(false);
    diary.note("nič");
    diary.trouble("nič", "nič");
    diary.activity(&said(What::Press, "run", "Spustiť"));
    diary.activity(&said(What::Problem, "", "nič"));
    diary.end();
    assert_eq!((bench.data.count(), bench.beside.count()), (0, 0));

    diary.panic("app/src/x.rs:1: Eva spadla");
    diary.note("nič");
    let text = bench.text();
    assert_eq!(
        lines(&text),
        [
            "Podrobný denník je vypnutý, toto je iba údaj o chybe.",
            "PÁD app/src/x.rs:1: <konto> spadla"
        ]
    );
    assert_eq!(previous(&bench.data.0, COMPUTER), Previous::Broken);
}

#[test]
fn switch_works_at_once_and_is_remembered() {
    let bench = Bench::new("prepinac");
    let mut diary = bench.diary(true);
    diary.note("pred");
    diary.switch(false);
    diary.note("po");
    diary.trouble("po", "po");
    let text = bench.text();
    assert_eq!(
        lines(&text),
        ["pred", "Podrobný denník sa vypol.", "Koniec denníka."]
    );
    diary.switch(false);
    diary.switch(true);
    diary.note("znova");
    diary.end();
    let files = all(&bench.data.0, COMPUTER);
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .any(|file| fs::read_to_string(file).unwrap().contains("  znova\r\n"))
    );

    let data = bench.data.0.join("Zora");
    assert!(is_wanted(&data));
    for _ in 0..2 {
        store(&data, false).unwrap();
        assert!(!is_wanted(&data));
    }
    for _ in 0..2 {
        store(&data, true).unwrap();
        assert!(is_wanted(&data));
    }
}

#[test]
fn unusable_folder_does_not_stop_the_program() {
    let bench = Bench::new("nejde");
    fs::write(bench.data.0.join("logy"), "súbor").unwrap();
    symlink(&bench.data.0, bench.beside.0.join("logy")).unwrap();
    let mut diary = bench.diary(true);
    diary.note("ďalej");
    let open = diary.file.as_ref().unwrap();
    assert!(open.file.is_none() && open.text.contains("  ďalej\r\n"));
    assert!(
        open.text
            .contains("CHYBA denník sa v profile konta nedá zapísať")
    );
    diary.end();
    assert_eq!(bench.data.count(), 1);
}

#[test]
fn typed_text_is_not_in_an_error() {
    let typed = ["PC 01".to_owned(), "a".to_owned(), "dielňa".to_owned()];
    let (text, clean) = (
        "názov „PC 01“ a účet DIELŇA",
        "názov „<text z poľa>“ a účet <text z poľa>",
    );
    let once = Typing::new(&typed);
    let twice = Typing::new(&typed);
    assert_eq!(with_typed(&Hidden::default()).clean(text), clean);
    drop(twice);
    // Druhý príkaz s tým istým textom ešte beží.
    assert_eq!(with_typed(&Hidden::default()).clean(text), clean);
    drop(once);
    assert_eq!(with_typed(&Hidden::default()).clean(text), text);
}

/// Pád príde uprostred príkazu a jeho text pozná iba Rust, nie program.
#[test]
fn typed_text_is_not_in_a_crash() {
    let bench = Bench::new("pad-pole");
    let mut diary = bench.diary(true);
    let typed = ["UCTAREN-07".to_owned(), "novakova".to_owned()];
    let done = command("skuska", &typed, || {
        diary.panic("byte index 3 is out of bounds of `UCTAREN-07` (novakova)");
        Ok(())
    });
    assert_eq!(done, Ok(()));
    let text = bench.text();
    let line = "PÁD byte index 3 is out of bounds of `<text z poľa>` (<text z poľa>)";
    assert_eq!(lines(&text), [line]);
}

#[test]
fn crash_of_a_command_is_its_error() {
    let result: Result<(), String> = command("skuska", &[], || panic!("naschvál"));
    assert_eq!(result, Err(CRASHED.to_owned()));
    assert_eq!(command("skuska", &[], || Ok(7)), Ok(7));
}

#[test]
fn place_of_a_crash_has_no_foreign_folders() {
    for (file, expected) in [
        ("app/src/run.rs", "app/src/run.rs"),
        (r"crates\zora-win\src\pipe.rs", "zora-win/src/pipe.rs"),
        (
            r"C:\Kontá\Eva\.cargo\registry\src\index.crates.io-1\tauri-2.1.0\src\app.rs",
            "tauri-2.1.0/src/app.rs",
        ),
        (
            "/rustc/abc/library/core/src/option.rs",
            "core/src/option.rs",
        ),
        ("C:/Kontá/Eva/main.rs", "main.rs"),
        ("src/main.rs", "src/main.rs"),
    ] {
        assert_eq!(short(file), expected);
    }
}
