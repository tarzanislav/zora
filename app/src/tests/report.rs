//! Správa pre vývojára z počítača v pamäti.

use std::path::PathBuf;

use super::*;
use crate::report::{Facts, LIMIT, build, diaries, save};
use crate::site;
use crate::view::Finding;

impl Bench {
    /// Správa z tohto počítača.
    pub fn report(
        &self,
        session: &Session<'_>,
        findings: Result<Vec<Finding>, String>,
        note: &str,
    ) -> String {
        let site = site::Site {
            windows: "11 Pro 25H2, zostava 26200".to_owned(),
            rights: "bežné, prihlásené konto",
            origin: "USB kľúč alebo karta",
            webview: "1.2.3".to_owned(),
        };
        let facts = Facts {
            site: &site,
            findings,
            last_texts: [None, Some(real(r"pád v C:\Kontá\Jana\x.rs"))],
            crashes: Ok(vec![real(CRASH)]),
            fast_startup: "hibernáciu počítač vie: áno, HiberbootEnabled: 1".to_owned(),
            current: None,
        };
        build(session, &self.host(), &facts, note)
    }
}

/// Skutočný názov priečinka by hlásila kontrola súkromia.
fn real(text: &str) -> String {
    text.replace("Kontá", "Users")
}

const CRASH: &str = "<Event><System><EventID>1000</EventID>\
    <TimeCreated SystemTime='2026-12-23T04:50:12.123Z'/><Computer>Eva-PC</Computer></System>\
    <EventData><Data Name='AppName'>Zora.exe</Data><Data>0.0.1</Data>\
    <Data>C:\\Kontá\\Jana Nová\\Zora.exe</Data><Data>a &lt;b&gt; &amp;lt;</Data></EventData></Event>";

fn state(bench: &Bench) -> Result<Vec<Finding>, String> {
    let host = bench.host();
    let choices = host.words.catalog.iter().map(|setting| Choice {
        id: setting.id.clone(),
        text: None,
    });
    inspect(
        host.words,
        &host.shop,
        &host.cleanup,
        choices.collect(),
        None,
    )
}

#[test]
fn report_tells_everything_in_one_text() {
    let bench = Bench::new("sprava");
    bench
        .set(bench.session(), &["pocitac.pomoc-na-dialku"])
        .unwrap();
    let logs = bench.data.0.join("logy");
    let write = |name: &str, text: &str| fs::write(logs.join(name), text).unwrap();
    write(
        "dennik-Eva-PC-2026-12-20-080000.txt",
        "ZORA\r\n       7  CHYBA inspect po 5 ms: nejde\r\n       9  Koniec denníka.\r\n",
    );
    let note = "Nešlo to.\nPotom Eva\treštartovala.\r\n===== Súhrn =====";
    let text = bench.report(&bench.session(), state(&bench), note);
    for part in [
        "Program beží z: USB kľúč alebo karta\r\n",
        "Rýchle spustenie: hibernáciu počítač vie: áno, HiberbootEnabled: 1\r\n",
        "Posledný beh (log-<počítač>-2026-12-22-090507.txt):\r\n    Hotovo\r\n",
        "Chyby v denníkoch nižšie: 1\r\n           7  CHYBA inspect po 5 ms: nejde\r\n",
        "Nešlo to.\r\nPotom <konto> reštartovala.\r\n",
        "\r\npocitac.pomoc-na-dialku – Už nastavené\r\n",
        "konto.pripony-suborov – Treba zmeniť\r\n",
        "konto: 0\r\n",
        "počítač: 1\r\n",
        "odobraté aplikácie: žiadne\r\n",
        ": pocitac.pomoc-na-dialku\r\n",
        r"pád v C:\Kontá\<konto>\x.rs",
        r"    C:\Kontá\<konto>\Zora.exe",
        "2026-12-23T04:50:12.123Z (svetový čas)\r\n    Zora.exe\r\n    0.0.1\r\n",
        "    a <b> &lt;\r\n",
        "===== Záznam log-<počítač>-2026-12-22-090507.txt =====",
        "===== Denník dennik-<počítač>-2026-12-20-080000.txt =====",
    ] {
        assert!(text.contains(&real(part)), "chýba „{part}“ v:\n{text}");
    }
    assert!(!text.contains("Eva") && !text.contains("Jana"), "{text}");
    assert_eq!(bench.computer.write_count(), 1);
}

/// V názvoch súborov je meno počítača bez podčiarkovníka a bodiek, ani to však do textu nepatrí.
#[test]
fn computer_is_hidden_even_as_it_is_in_file_names() {
    let mut bench = Bench::new("sprava-nazov");
    bench.name = "LAB_PC1".to_owned();
    bench
        .set(bench.session(), &["pocitac.pomoc-na-dialku"])
        .unwrap();
    let logs = bench.data.0.join("logy");
    fs::write(logs.join("dennik-LAB-PC1-2026-12-20-080000.txt"), "x").unwrap();
    let text = bench.report(&bench.session(), Ok(Vec::new()), "");
    assert!(
        text.contains("Záznam log-<počítač>-2026") && text.contains("Denník dennik-<počítač>-")
    );
    assert!(!text.contains("LAB"), "{text}");
}

/// Založí staré súbory na oboch miestach a k nim také, ktorých sa ZORA nesmie dotknúť.
fn old_files(bench: &Bench, what: &str, count: u64) -> [PathBuf; 2] {
    [&bench.data.0, &bench.beside.0].map(|folder| {
        let logs = folder.join("logy");
        fs::create_dir_all(&logs).unwrap();
        for n in 0..count {
            let path = logs.join(format!("{what}-Eva-PC-2026-01-01-{n:06}.txt"));
            let file = fs::File::create(path).unwrap();
            let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(n);
            file.set_modified(time).unwrap();
        }
        for other in [
            "Eva-PC-2-2026-01-01-000000",
            "Eva-PC-moj",
            "Ina-2026-01-01-000000",
        ] {
            fs::write(logs.join(format!("{what}-{other}.txt")), "cudzie").unwrap();
        }
        logs
    })
}

#[test]
fn only_the_newest_own_logs_and_reports_are_kept() {
    let bench = Bench::new("sprava-pocet");
    let folders = old_files(&bench, "log", 60);
    old_files(&bench, "sprava", 30);
    let summary = bench
        .set(bench.session(), &["pocitac.pomoc-na-dialku"])
        .unwrap();
    assert!(summary.file.unwrap().exists());
    let saved = save(&bench.host(), "text").unwrap();
    assert!(saved.exists());
    for (folder, reports) in folders.iter().zip([30, crate::report::KEEP]) {
        let count = |what: &str| {
            let files = fs::read_dir(folder).unwrap();
            let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
            names.filter(|name| name.starts_with(what)).count()
        };
        assert_eq!(count("log-"), crate::log::KEEP + 3);
        // Správa sa ukladá iba vedľa programu.
        assert_eq!(count("sprava-"), reports + 3);
        let kept = |n: u64| {
            folder
                .join(format!("log-Eva-PC-2026-01-01-{n:06}.txt"))
                .exists()
        };
        assert!(!kept(10) && kept(11));
    }
}

/// Súbory môžu chýbať, byť poškodené, obrovské alebo nastražené.
#[test]
fn damaged_files_do_not_stop_the_report() {
    let bench = Bench::new("sprava-poskodena");
    let empty = bench.report(&bench.session(), Err("nejde Eva".to_owned()), "");
    assert!(empty.contains("zatiaľ nebol") && empty.contains("(nenapísal nič)"));
    assert!(empty.contains("Nedajú sa zistiť: nejde <konto>"));

    let logs = bench.data.0.join("logy");
    fs::create_dir(&logs).unwrap();
    fs::write(logs.join("log-1.txt"), [0xff, 0xfe, 0, 7, b'x']).unwrap();
    fs::write(logs.join("log-2.txt"), "ž".repeat(3 * 1024 * 1024)).unwrap();
    fs::create_dir(logs.join("log-3.txt")).unwrap();
    fs::write(logs.join("dennik-Eva-PC-2026-12-20-080000.txt"), "").unwrap();
    #[cfg(unix)]
    {
        let secret = bench.shared.0.join("tajne.txt");
        fs::write(&secret, "tajne-7").unwrap();
        std::os::unix::fs::symlink(&secret, logs.join("log-4.txt")).unwrap();
    }
    fs::write(bench.data.0.join("1700000000000.json"), "{").unwrap();
    let text = bench.report(&bench.session(), Ok(Vec::new()), &"č".repeat(5000));
    for part in ["log-1.txt", "log-2.txt", "stred je vynechaný", "konto: 1"] {
        assert!(text.contains(part), "chýba „{part}“");
    }
    assert!(!text.contains("log-3.txt") && !text.contains("tajne-7"));
    assert!(text.matches('č').count() < 1300);
    assert!(text.contains("koniec v ňom chýba"));
    assert!(text.len() <= LIMIT);

    let long = bench.report(&bench.session(), Err("ž".repeat(LIMIT)), "");
    assert!(long.len() <= LIMIT && long.ends_with("(správa je skrátená)\r\n"));
}

/// Pri hľadaní chyby pomôže denník, v ktorom chyba je, aj keď medzitým boli dobré.
#[test]
fn diary_with_a_problem_has_priority() {
    let bench = Bench::new("sprava-denniky");
    let logs = bench.data.0.join("logy");
    fs::create_dir(&logs).unwrap();
    let good = "       1  Koniec denníka.\r\n";
    for (day, text) in [(1, "       1  PÁD x\r\n"), (2, good), (3, good), (4, good)] {
        let path = logs.join(format!("dennik-Eva-PC-2026-12-0{day}-080000.txt"));
        fs::write(&path, text).unwrap();
        let time = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(day * 1000);
        fs::File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }
    let days = |current: Option<&(String, String)>| -> Vec<String> {
        let found = diaries(&bench.host(), current).into_iter();
        found.map(|(name, _)| name).collect()
    };
    let name = |day| format!("dennik-Eva-PC-2026-12-0{day}-080000.txt");
    assert_eq!(days(None), [name(4), name(1)]);
    let current = ("dennik-Eva-PC-2026-12-04-080000".to_owned(), String::new());
    assert_eq!(days(Some(&current)), [current.0.clone(), name(1)]);
    fs::remove_file(logs.join(name(1))).unwrap();
    assert_eq!(days(None), [name(4), name(3)]);
}

#[test]
fn report_is_a_single_new_file_preferably_beside_the_program() {
    let bench = Bench::new("sprava-subor");
    let host = bench.host();
    for _ in 0..2 {
        let path = save(&host, "text").unwrap();
        assert!(path.starts_with(&bench.beside.0));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("sprava-Eva-PC-20") && name.ends_with(".txt"));
        assert_eq!(fs::read_to_string(path).unwrap(), "text");
    }
    let made = fs::read_dir(bench.beside.0.join("logy")).unwrap();
    assert_eq!(made.count(), 2);
    assert_eq!(bench.data.count(), 0);
    let host = Host {
        beside: Some(bench.beside.0.join("nie je")),
        ..bench.host()
    };
    assert!(save(&host, "text").unwrap().starts_with(&bench.data.0));
    let host = Host {
        beside: None,
        data: None,
        ..bench.host()
    };
    assert!(save(&host, "text").is_err());
}
