//! Profily na disku a beh bez otázok na počítači v pamäti.

use std::ffi::OsString;

use zora_core::choice::Choice;
use zora_core::profile::Theme;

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
        save(&self.host(), draft, &self.catalog)
    }

    /// Beh bez otázok a jeho záznam.
    fn unattended(&self, session: Session<'_>, args: &[&str], elevated: bool) -> (u8, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let code = perform(session, &self.host(), &args, elevated);
        let logs = fs::read_dir(self.data.0.join("logy")).unwrap();
        let mut logs: Vec<_> = logs.map(|file| file.unwrap().path()).collect();
        logs.sort_by_key(|path| (path.as_os_str().len(), path.clone()));
        let path = logs.pop().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let copy = self.beside.0.join("logy").join(path.file_name().unwrap());
        assert_eq!(fs::read_to_string(copy).unwrap(), text);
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

    fn profile(&self, name: &str, text: &str) {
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
    let saved = save(&host, wanted.clone(), &bench.catalog);
    assert!(matches!(saved, Ok(Saved::Elsewhere { .. })), "{saved:?}");
    let wanted = Draft {
        shelf: Shelf::Account,
        ..wanted
    };
    assert_eq!(save(&host, wanted, &bench.catalog), Ok(done(&[])));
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
    // druhý beh ani ukážka už nemajú čo meniť
    for mode in ["--bez-otazok", "--iba-ukaz"] {
        let (code, text) = bench.unattended(bench.refused(), &[mode, "Zora"], false);
        assert_eq!((code, bench.computer.write_count()), (0, 2), "{text}");
    }
    assert_eq!(bench.undo(bench.session()).title, "Hotovo");
}

#[test]
fn profile_of_the_account_is_used_only_without_administrator_rights() {
    let bench = Bench::new("moj-profil");
    bench
        .save(draft(Shelf::Account, "Moj", &[(HELP, None)]))
        .unwrap();
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "Moj"], true);
    assert_eq!((code, bench.computer.write_count()), (4, 0), "{text}");
    assert!(text.contains("vedľa programu nie je"));
    let (code, _) = bench.unattended(bench.session(), &["--bez-otazok", "Moj"], false);
    assert_eq!(code, 0);
}

#[test]
fn administrator_changes_only_the_computer() {
    let bench = Bench::new("spravca");
    bench.profile("Zora", BOTH);
    let (code, text) = bench.unattended(bench.elevated(), &["--iba-ukaz", "Zora"], true);
    assert_eq!((code, bench.computer.write_count()), (2, 0), "{text}");
    let (code, text) = bench.unattended(bench.elevated(), &["--bez-otazok", "Zora"], true);
    assert_eq!((code, bench.computer.write_count()), (6, 1), "{text}");
    assert!(text.contains("Vynechané: beží s právami správcu"));
    bench.profile(
        "Konto",
        r#"{"format":1,"volby":[{"id":"konto.pripony-suborov"}]}"#,
    );
    let (code, _) = bench.unattended(bench.elevated(), &["--bez-otazok", "Konto"], true);
    assert_eq!((code, bench.computer.write_count()), (3, 1));
}

#[test]
fn every_other_end_has_its_own_code() {
    let bench = Bench::new("kody");
    bench.profile("Zora", BOTH);
    let (code, text) = bench.unattended(bench.refused(), &["--bez-otazok", "Zora"], false);
    assert_eq!(code, 5, "{text}");
    assert!(text.contains(REFUSED));

    // neznáma voľba sa vynechá, takže to nie je všetko
    let newer = BOTH.replace("[{", r#"[{"id":"konto.sietovy-disk","cesta":"x"},{"#);
    bench.profile("Novsi", &newer);
    let (code, text) = bench.unattended(bench.session(), &["--bez-otazok", "Novsi"], false);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("Hotovo iba čiastočne") && text.contains("konto.sietovy-disk"));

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
