//! Profily na disku a beh bez otázok na počítači v pamäti.

use std::ffi::OsString;

use zora_core::choice::Choice;
use zora_core::profile::{Address, Theme};

use super::*;
use crate::profiles::{Draft, Listed, Saved, Shelf, list, load, save};
use crate::unattended::perform;

fn draft(shelf: Shelf, name: &str, choices: &[(&str, Option<&str>)]) -> Draft {
    let choices = choices.iter().map(|(id, text)| Choice {
        id: (*id).to_owned(),
        text: text.map(ToOwned::to_owned),
    });
    Draft {
        shelf,
        name: name.to_owned(),
        look: Some("tiles".to_owned()),
        theme: Some(Theme::Night),
        choices: choices.collect(),
        drive: None,
        unique: false,
        replace: false,
    }
}

fn done(notes: &[&str]) -> Saved {
    Saved::Done {
        notes: notes.iter().map(ToString::to_string).collect(),
    }
}

impl Bench {
    fn save(&self, draft: Draft) -> Result<Saved, String> {
        save(&self.host(), draft, true, &self.catalog)
    }

    /// Beh bez otázok: kód a záznam. S právami správcu namiesto záznamu krátky výsledok a overenie,
    /// že sa do priečinka konta ani programu nezapísalo nič.
    pub fn unattended(&self, session: Session<'_>, args: &[&str], elevated: bool) -> (u8, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let host = Host {
            data: (!elevated).then(|| self.data.0.clone()),
            unattended: true,
            ..self.host()
        };
        let logs = [&self.data, &self.beside].map(|folder| folder.0.join("logy"));
        for folder in &logs {
            let _ = fs::remove_dir_all(folder);
        }
        let before = (self.data.count(), self.beside.count());
        let (code, result) = perform(session, &host, &args, elevated);
        without_names(&result, &["Eva"]);
        assert!(result.contains(&format!(", kód {code}\r\n")), "{result}");
        if elevated {
            assert_eq!((self.data.count(), self.beside.count()), before);
            return (code, result);
        }
        let texts = logs.map(|folder| {
            let files = fs::read_dir(folder).unwrap();
            let files: Vec<_> = files.map(|file| file.unwrap().path()).collect();
            assert_eq!(files.len(), 1, "{files:?}");
            fs::read_to_string(&files[0]).unwrap()
        });
        let [text, copy] = texts;
        assert_eq!(text, copy);
        assert!(text.ends_with("Koniec záznamu.\r\n"), "{text}");
        without_names(&text, &["Eva"]);
        (code, text)
    }

    /// Program s právami správcu: konto sa nemení a skrytá časť beží v ňom.
    fn elevated(&self) -> Session<'_> {
        Session {
            account: Err("beží s právami správcu".to_owned()),
            ..self.session()
        }
    }

    pub fn profile(&self, name: &str, text: &str) {
        fs::write(self.beside.0.join(format!("{name}.json")), text).unwrap();
    }
}

#[test]
fn saved_choice_is_listed_and_loaded_back() {
    let bench = Bench::new("profil");
    let chosen = [(EXTENSIONS, None), (GROUP, Some("SKUPINA"))];
    assert_eq!(
        bench.save(draft(Shelf::Program, "Zora", &chosen)),
        Ok(done(&[]))
    );
    assert_eq!(
        bench.save(draft(Shelf::Account, "Dielňa 2", &chosen)),
        Ok(done(&[]))
    );
    let listed = |shelf, name: &str| Listed {
        shelf,
        name: name.to_owned(),
    };
    // čo profil byť nemôže, v zozname nie je
    bench.profile("Zora.priklad", "{}");
    fs::write(bench.beside.0.join("poznamky.txt"), "").unwrap();
    fs::create_dir(bench.beside.0.join("priecinok.json")).unwrap();
    assert_eq!(
        list(&bench.host()),
        [
            listed(Shelf::Program, "Zora"),
            listed(Shelf::Account, "Dielňa 2")
        ]
    );
    let opened = load(&bench.host(), Shelf::Account, "Dielňa 2", &bench.catalog).unwrap();
    let opened = format!("{opened:?}");
    for part in ["tiles", "Night", EXTENSIONS, "SKUPINA", "notes: []"] {
        assert!(opened.contains(part), "{opened}");
    }
    let nowhere = load(&bench.host(), Shelf::Program, "Dielňa 2", &bench.catalog);
    assert!(nowhere.unwrap_err().contains("nie je"));
    assert_eq!(bench.computer.write_count(), 0);
}

/// Okno pošle o disku iba písmeno, cestu a meno. Heslo sa programu na uloženie ani poslať nedá.
#[test]
fn network_drive_is_saved_without_a_password() {
    let bench = Bench::new("disk-v-profile");
    let mut wanted = draft(Shelf::Program, "Zora", &[(DRIVE, None), (EXTENSIONS, None)]);
    wanted.drive = Some(Address {
        letter: "S".to_owned(),
        path: r"\\server\adresar\".to_owned(),
        user: "meno-konta".to_owned(),
    });
    assert_eq!(bench.save(wanted), Ok(done(&[])));
    let text = fs::read_to_string(bench.beside.0.join("Zora.json")).unwrap();
    assert!(
        text.contains(r#""cesta": "\\\\server\\adresar","#)
            && text.contains(r#""meno": "meno-konta""#)
    );
    assert!(!text.to_lowercase().contains("hesl") && !text.to_lowercase().contains("passw"));
    let opened = load(&bench.host(), Shelf::Program, "Zora", &bench.catalog).unwrap();
    let opened = format!("{opened:?}");
    assert!(
        opened.contains("meno-konta") && opened.contains("dopíš heslo"),
        "{opened}"
    );
    // bez písmena a cesty by sa nedal ani načítať
    assert!(
        bench
            .save(draft(Shelf::Program, "Iny", &[(DRIVE, None)]))
            .is_err()
    );

    let address = r#""letter":"S","path":"\\\\server\\adresar","user":"meno-konta""#;
    let read = |more: &str| serde_json::from_str::<Address>(&format!("{{{address}{more}}}"));
    assert!(read("").is_ok());
    for field in ["password", "secret", "heslo"] {
        assert!(read(&format!(r#","{field}":"x""#)).is_err());
    }
}

#[test]
fn existing_profile_is_replaced_only_after_a_yes() {
    let bench = Bench::new("prepis");
    let path = bench.beside.0.join("Zora.json");
    fs::write(&path, "cudzie").unwrap();
    let mut again = draft(Shelf::Program, "Zora", &[(EXTENSIONS, None)]);
    assert_eq!(bench.save(again.clone()), Ok(Saved::Exists));
    assert_eq!(fs::read_to_string(&path).unwrap(), "cudzie");
    again.replace = true;
    assert_eq!(bench.save(again), Ok(done(&[])));
    assert!(fs::read_to_string(&path).unwrap().contains(EXTENSIONS));
    // dočasný súbor po sebe nenechá
    assert_eq!(bench.beside.count(), 1);
}

#[test]
fn computer_name_is_saved_only_on_request() {
    let bench = Bench::new("jedinecny");
    let mut both = draft(
        Shelf::Program,
        "Zora",
        &[(NAME, Some("PC-01")), (EXTENSIONS, None)],
    );
    let Ok(Saved::Done { notes }) = bench.save(both.clone()) else {
        panic!("profil sa neuložil")
    };
    assert!(notes[0].contains("Názov počítača"));
    let path = bench.beside.0.join("Zora.json");
    assert!(!fs::read_to_string(&path).unwrap().contains("PC-01"));
    (both.unique, both.replace) = (true, true);
    assert_eq!(bench.save(both), Ok(done(&[])));
    assert!(fs::read_to_string(&path).unwrap().contains("PC-01"));
    let opened = load(&bench.host(), Shelf::Program, "Zora", &bench.catalog).unwrap();
    assert!(format!("{opened:?}").contains("nesmú mať rovnaký"));
}

#[test]
fn nothing_is_written_for_a_wrong_name_or_choice() {
    let bench = Bench::new("zly-profil");
    for name in ["../Zora", r"C:\Zora", "Zora.json", "NUL", ""] {
        assert!(bench.save(draft(Shelf::Program, name, &[])).is_err());
        assert!(load(&bench.host(), Shelf::Program, name, &bench.catalog).is_err());
    }
    for choice in [
        ("neznama.volba", None),
        (GROUP, Some("MOJA SKUPINA")),
        (GROUP, None),
    ] {
        assert!(
            bench
                .save(draft(Shelf::Program, "Zora", &[choice]))
                .is_err()
        );
    }
    assert_eq!((bench.beside.count(), bench.data.count()), (0, 0));
}

#[test]
fn unusable_folder_offers_another_place() {
    let bench = Bench::new("inam");
    let mut host = bench.host();
    host.beside = Some(bench.beside.0.join("zmizol"));
    let wanted = draft(Shelf::Program, "Zora", &[(EXTENSIONS, None)]);
    let saved = save(&host, wanted.clone(), true, &bench.catalog);
    assert!(matches!(saved, Ok(Saved::Elsewhere { .. })), "{saved:?}");
    let wanted = Draft {
        shelf: Shelf::Account,
        ..wanted
    };
    assert_eq!(save(&host, wanted, true, &bench.catalog), Ok(done(&[])));
}

/// Odkaz namiesto súboru aj priečinka: nečíta sa cez neho ani nezapisuje.
#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    use std::os::unix::fs::symlink;

    let bench = Bench::new("odkazy");
    let secret = bench.shared.0.join("tajne.json");
    let text = r#"{"format":1,"volby":[{"id":"konto.pripony-suborov"}]}"#;
    fs::write(&secret, text).unwrap();
    symlink(&secret, bench.beside.0.join("Zora.json")).unwrap();
    assert!(list(&bench.host()).is_empty());
    let read = load(&bench.host(), Shelf::Program, "Zora", &bench.catalog);
    assert!(read.unwrap_err().contains("obyčajný"));
    let mut wanted = draft(Shelf::Program, "Zora", &[(HELP, None)]);
    assert_eq!(bench.save(wanted.clone()), Ok(Saved::Exists));
    wanted.replace = true;
    assert_eq!(bench.save(wanted), Ok(done(&[])));
    assert_eq!(fs::read_to_string(&secret).unwrap(), text);

    symlink(&bench.shared.0, bench.data.0.join("profily")).unwrap();
    let wanted = draft(Shelf::Account, "Zora", &[(HELP, None)]);
    assert!(bench.save(wanted).is_err());
    assert_eq!(bench.shared.count(), 1);
}

const ONLY_TOLD: &str = "reštartuj počítač. ZORA to bez otázok neurobí.";
const BOTH: &str =
    r#"{"format":1,"volby":[{"id":"pocitac.pomoc-na-dialku"},{"id":"konto.pripony-suborov"}]}"#;

#[test]
fn unattended_run_sets_everything_and_says_it_with_zero() {
    let bench = Bench::new("bez-otazok");
    bench.profile("Zora", BOTH);
    let (code, text) = bench.unattended(bench.session(), &["--iba-ukaz", "Zora"], false);
    assert_eq!((code, bench.computer.write_count()), (2, 0), "{text}");
    for part in [
        "iba ukážka vybraných volieb (2)",
        "Treba zmeniť",
        "\r\nIba ukážka, nič sa nezmenilo\r\n",
        "treba zmeniť: 2.",
    ] {
        assert!(text.contains(part), "chýba „{part}“:\n{text}");
    }
    let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", "Zora"], false);
    assert_eq!((code, bench.computer.write_count()), (0, 2), "{text}");
    assert!(
        text.contains("Bez otázok podľa profilu „Zora“\r\n") && text.contains("\r\nHotovo\r\n")
    );
    // Reštart sa iba oznámi, tento režim ho ani nevie spustiť.
    assert!(
        text.contains(ONLY_TOLD) && text.contains("\r\nSlabší počítač: "),
        "{text}"
    );
    assert!(!include_str!("../unattended.rs").contains("restart"));
    // druhý beh ani ukážka už nemajú čo meniť
    for mode in ["--bez-otazok", "--iba-ukaz"] {
        let (code, text) = bench.unattended(bench.refused(), &[mode, "Zora"], false);
        assert_eq!((code, bench.computer.write_count()), (0, 2), "{text}");
    }
    assert_eq!(bench.undo(bench.session()).title, "Hotovo");
}

/// Protichodné voľby neuloží okno ani ich nevykoná beh bez otázok.
#[test]
fn settings_that_exclude_each_other_are_refused_everywhere() {
    let bench = Bench::new("protichodne");
    let rivals = ["pocitac.obrazovka-spanok", "pocitac.spanok-v-sieti"];
    let both = rivals.map(|id| (id, None));
    let saved = bench.save(draft(Shelf::Program, "Zora", &both));
    assert!(saved.unwrap_err().contains("vylučujú"));
    let entries = rivals.map(|id| format!(r#"{{"id":"{id}"}}"#)).join(",");
    bench.profile("Zora", &format!(r#"{{"format":1,"volby":[{entries}]}}"#));
    assert!(
        load(&bench.host(), Shelf::Program, "Zora", &bench.catalog)
            .unwrap_err()
            .contains("vylučujú")
    );
    for elevated in [false, true] {
        let session = if elevated {
            bench.elevated()
        } else {
            bench.session()
        };
        let args = ["--bez-otazok", "Zora"];
        let (code, text) = bench.unattended(session, &args, elevated);
        assert!(code == 4 && text.contains("vylučujú"), "{code}: {text}");
    }
    assert_eq!(bench.computer.write_count(), 0);
}

#[test]
fn only_a_profile_beside_the_program_is_used() {
    let bench = Bench::new("moj-profil");
    bench
        .save(draft(Shelf::Account, "Moj", &[(HELP, None)]))
        .unwrap();
    for elevated in [false, true] {
        let args = ["--bez-otazok", "Moj"];
        let (code, text) = bench.unattended(bench.session(), &args, elevated);
        assert_eq!((code, bench.computer.write_count()), (4, 0), "{text}");
        assert!(text.contains("vedľa programu nie je"));
    }
}

/// Opakované spúšťanie, napríklad pri každom prihlásení, nesmie nič hromadiť.
#[test]
fn runs_that_change_nothing_keep_a_single_log() {
    let bench = Bench::new("opakovanie");
    bench.profile("Zora", BOTH);
    bench.profile("Zly", "{");
    let host = Host {
        unattended: true,
        ..bench.host()
    };
    let run = |mode: &str, name: &str| {
        let args = [mode, name].map(OsString::from);
        perform(bench.session(), &host, &args, false).0
    };
    let logs = || {
        let files = fs::read_dir(bench.data.0.join("logy")).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        assert_eq!(
            fs::read_dir(bench.beside.0.join("logy")).unwrap().count(),
            names.len()
        );
        names
    };
    assert_eq!(run("--iba-ukaz", "Zora"), 2);
    assert_eq!(run("--bez-otazok", "Zora"), 0);
    let (records, shared) = (bench.data.records().numbers(), bench.shared.count());
    for _ in 0..3 {
        assert_eq!(run("--bez-otazok", "Zora"), 0);
        assert_eq!(run("--bez-otazok", "Zly"), 4);
    }
    let expected = [
        "log-Eva-PC-2026-12-22-090507.txt",
        "log-Eva-PC-bez-zmeny.txt",
    ];
    assert_eq!(logs(), expected);
    let last = bench.data.0.join("logy").join(expected[1]);
    assert!(
        fs::read_to_string(last)
            .unwrap()
            .contains("Práca sa nezačala")
    );
    assert_eq!(
        (bench.data.records().numbers(), bench.shared.count()),
        (records, shared)
    );
}

/// Beh s právami správcu nemá záznam konta. Okno ho aj tak ponúkne vrátiť, a to samostatne pred
/// starším behom konta, a nakoniec je všetko ako na začiatku.
#[test]
fn window_offers_to_undo_a_run_without_an_account_record() {
    let bench = Bench::new("vratenie-spravcu");
    bench.profile("Zora", BOTH);
    let args = ["--bez-otazok", "Zora"];
    let (code, result) = bench.unattended(bench.elevated(), &args, true);
    assert!(code == 6 && result.contains(ONLY_TOLD), "{result}");
    let plan = bench.plan();
    assert_eq!(plan.confirm, Some("Vrátiť zmeny"));
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(bench.undo(bench.session()).title, "Hotovo");
    assert_eq!(bench.plan().confirm, None);

    bench.set(bench.session(), &[EDGE, EXTENSIONS]).unwrap();
    assert_eq!(bench.unattended(bench.elevated(), &args, true).0, 6);
    let plan = bench.plan();
    let rows: Vec<_> = plan.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(rows, [HELP], "skorší beh konta príde na rad až potom");
    while bench.plan().confirm.is_some() {
        assert_eq!(bench.undo(bench.session()).title, "Hotovo");
    }
    let changed = bench
        .set(bench.session(), &[HELP, EDGE, EXTENSIONS])
        .unwrap();
    assert!(
        kinds(&changed)
            .iter()
            .all(|(_, kind)| *kind == Kind::Changed)
    );
}

#[test]
fn computer_name_needs_a_profile_of_the_same_name() {
    let named = |text: &str| {
        format!(
            r#"{{"format":1,"volby":[{{"id":"pocitac.nazov","text":"{text}"}},{{"id":"pocitac.pomoc-na-dialku"}}]}}"#
        )
    };
    let mut bench = Bench::new("rovnaky-nazov");
    bench.computer = Computer::with_names("Dielna-7", "Povodna");
    bench.profile("Zora", &named("PC-01"));
    bench.profile("pc-01", &named("PC-01"));
    let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", "Zora"], false);
    assert_eq!((code, bench.computer.write_count()), (2, 1), "{text}");
    assert!(text.contains("Názov počítača sa nenastaví"), "{text}");
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "pc-01"], true);
    assert_eq!((code, bench.computer.write_count()), (0, 2), "{text}");
    without_names(&text, &["Dielna-7"]);
}

/// Slová programu sa nečistia, značka uprostred nich by názov skupiny prezradila.
#[test]
fn result_does_not_reveal_a_group_named_like_a_word() {
    let mut bench = Bench::new("slovo");
    bench.computer = Computer::with_names("Dielna-7", "volieb");
    let group = r#"{"format":1,"volby":[{"id":"pocitac.skupina","text":"skupina"}]}"#;
    bench.profile("Zora", group);
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "Zora"], true);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Počet volieb – zmenené: 1.") && text.contains("Pracovná skupina"));
    assert!(!text.contains('<'), "{text}");
}

#[test]
fn network_drive_is_left_out_with_an_explanation() {
    let bench = Bench::new("bez-disku");
    let drive = catalog();
    let mut drive = drive.iter().filter(|s| s.drive_example().is_some());
    // Vynecháva sa podľa označenia, preto musí byť to isté ako v katalógu.
    assert_eq!(drive.next().unwrap().id, DRIVE);
    assert!(drive.next().is_none());
    let drive =
        r#"{"id":"konto.sietovy-disk","pismeno":"S","cesta":"\\\\server\\adresar","meno":"Eva"}"#;
    bench.profile("Zora", &BOTH.replace("[{", &format!("[{drive},{{")));
    bench.profile("Disk", &format!(r#"{{"format":1,"volby":[{drive}]}}"#));
    for (name, expected) in [("Zora", 2), ("Disk", 4)] {
        let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", name], false);
        assert_eq!(code, expected, "{text}");
        assert!(text.contains("Sieťový disk sa bez otázok nepripája"));
        assert!(!text.contains("nepozná"));
    }
}

#[test]
fn administrator_changes_only_the_computer() {
    let bench = Bench::new("spravca");
    bench.profile("Zora", BOTH);
    let (code, text) = bench.unattended(bench.elevated(), &["--iba-ukaz", "Zora"], true);
    assert_eq!((code, bench.computer.write_count()), (2, 0), "{text}");
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "Zora"], true);
    assert_eq!((code, bench.computer.write_count()), (6, 1), "{text}");
    assert!(
        text.contains("Vynechané – beží s právami správcu: konto.pripony-suborov"),
        "{text}"
    );
    bench.profile(
        "Konto",
        r#"{"format":1,"volby":[{"id":"konto.pripony-suborov"}]}"#,
    );
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "Konto"], true);
    // vstavaný správca, ktorý chcel iba konto: potichu to prejsť nesmie
    assert_eq!((code, bench.computer.write_count()), (3, 1));
    assert!(text.contains("Vynechané – beží s právami správcu"));
}

#[test]
fn every_other_end_has_its_own_code() {
    let bench = Bench::new("kody");
    bench.profile("Zora", BOTH);
    let (code, text) = bench.unattended(bench.refused(), &["--bez-otazok", "Zora"], false);
    assert_eq!(code, 5, "{text}");
    assert!(text.contains(REFUSED));

    // neznáma voľba sa vynechá, takže to nie je všetko
    let newer = BOTH.replace("[{", r#"[{"id":"konto.nova-volba","cesta":"x"},{"#);
    bench.profile("Novsi", &newer);
    let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", "Novsi"], false);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("Hotovo iba čiastočne") && text.contains("nepozná: č. 1."));

    let writes = bench.computer.write_count();
    bench.profile("Heslo", r#"{"format":1,"heslo":"<tajne-7>","volby":[]}"#);
    bench.profile("Prazdny", r#"{"format":1,"volby":[]}"#);
    bench.profile("Pokazeny", "{");
    for args in [
        &["--bez-otazok", "Heslo"][..],
        &["--bez-otazok", "Prazdny"],
        &["--bez-otazok", "Pokazeny"],
        &["--bez-otazok", "Nie je"],
        &["--bez-otazok", "Zora.json"],
        &["--bez-otazok", r"..\Zora"],
        &["--bez-otazok", r"C:\Zora"],
        &["--bez-otazok"],
        &["--bez-otazok", "Zora", "Zora"],
        &["--BEZ-OTAZOK", "Zora"],
        &["Zora"],
        &["--skryta-cast"],
        &["", ""],
    ] {
        let (code, text) = bench.unattended(bench.session(), args, false);
        assert_eq!(code, 4, "{args:?}: {text}");
        assert!(text.contains("Práca sa nezačala") && !text.contains("tajne-7"));
    }
    assert_eq!(bench.computer.write_count(), writes);

    // práve pracuje okno
    let lock = fs::File::create(bench.data.0.join("praca.lock")).unwrap();
    lock.lock().unwrap();
    let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", "Zora"], false);
    assert_eq!(code, 1);
    assert!(text.contains("iné okno ZORY"));
}

#[test]
fn failure_of_everything_is_not_a_partial_success() {
    let bench = Bench::new("nic-sa-nepodarilo");
    bench.profile(
        "Konto",
        r#"{"format":1,"volby":[{"id":"konto.pripony-suborov"}]}"#,
    );
    let mut session = bench.session();
    session.system = Box::new(Broken {
        inner: bench.computer.clone(),
        fail: |_| Some(SystemError::Denied),
    });
    let (code, _) = bench.unattended(session, &["--bez-otazok", "Konto"], false);
    assert_eq!(code, 3);
}
