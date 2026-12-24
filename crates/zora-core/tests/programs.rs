//! Skúšky zoznamu programov na vymyslených príkladoch: čo sa odmietne, ako sa pozná nainštalovaný
//! program a kedy je údaj priveľmi starý.

use zora_core::programs::{
    Added, Age, Day, Entry, Found, Identity, Presence, Program, embedded, load, uninstaller,
};

/// Správny vymyslený program; skúšky v ňom menia vždy iba jednu vec.
const PROGRAM: &str = r#"{ "id": "program.vzor", "name": "Vzor", "publisher": "Vydavateľ",
    "license": "MIT", "website": "https://www.example.com/", "description": "Na skúšku.",
    "side_effect": "Žiadny.", "section": "Nástroje", "version": "26.1", "verified": "2026-12-23",
    "url": "https://download.example.com/a/vzor.exe?x=1", "size": 1650000, "disk": 6,
    "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "kind": "nullsoft", "parameters": "/S /D={target}", "uninstall": "/S",
    "folder": "Vzor", "installed": { "key": "Vzor", "name": "Vzor" },
    "updates_itself": false, "minutes": 5, "signer": null }"#;

/// Kód jednej verzie balíka MSI a kód spoločný pre všetky.
const CODE: &str = "{0A1B2C3D-0000-1111-2222-333344445555}";
const FAMILY: &str = "{0A1B2C3D-0000-1111-2222-333344446666}";

fn file(programs: &str) -> String {
    format!(r#"{{ "format": 1, "number": 1, "programs": [{programs}] }}"#)
}

fn program() -> Program {
    load("vzor.json", &file(PROGRAM))
        .unwrap()
        .programs
        .remove(0)
}

/// Zoznam musí byť odmietnutý práve pre jednu chybu, ktorej text obsahuje `expected`.
#[track_caller]
fn rejected(text: &str, expected: &str) {
    let found = load("vzor.json", text).expect_err("zoznam mal byť odmietnutý");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains(expected), "{found:?}");
}

#[track_caller]
fn rejected_after(from: &str, to: &str, expected: &str) {
    assert!(PROGRAM.contains(from), "v príklade chýba {from}");
    rejected(&file(&PROGRAM.replacen(from, to, 1)), expected);
}

#[test]
fn embedded_list_is_correct() {
    for program in embedded().unwrap().programs {
        assert!(program.address().is_some(), "{}", program.id);
    }
}

#[test]
fn list_is_read_strictly() {
    assert_eq!(load("vzor.json", &file("")).unwrap().programs, []);
    rejected("{", "nedá prečítať");
    rejected(
        &file(PROGRAM).replace("\"format\": 1", "\"format\": 2"),
        "verzia formátu 2",
    );
    rejected(
        &file(PROGRAM).replace("\"number\": 1", "\"number\": 0"),
        "jednotkou",
    );
    rejected_after("\"minutes\": 5,", "", "minutes");
    rejected_after(", \"signer\": null", "", "signer");
    rejected_after("\"minutes\": 5", "\"minutes\": 5, \"run\": \"cmd\"", "run");
    rejected_after("\"nullsoft\"", "\"script\"", "script");
    rejected_after("2026-12-23", "2026-02-30", "deň");
    let two = format!(
        "{PROGRAM}, {}",
        PROGRAM.replace("program.vzor", "program.iny")
    );
    let found = load("vzor.json", &file(&two)).unwrap_err();
    assert_eq!(found.len(), 2, "{found:?}");
    // Časť zoznamu sa začína iba raz, inak by mala dva nadpisy.
    let other = |name: &str, section: &str| {
        let other = PROGRAM.replace("Nástroje", section);
        let other = other.replace("program.vzor", &format!("program.{name}"));
        other.replace("\"Vzor\"", &format!("\"{name}\""))
    };
    let (same, java) = (other("a", "Nástroje"), other("b", "Java"));
    assert!(load("vzor.json", &file(&format!("{PROGRAM}, {same}, {java}"))).is_ok());
    rejected(&file(&format!("{PROGRAM}, {java}, {same}")), "za sebou");
}

#[test]
fn wrong_values_are_refused() {
    let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    for (from, to, expected) in [
        ("program.vzor", "pocitac.vzor", "označenie"),
        ("program.vzor", "program.Vzor", "označenie"),
        ("program.vzor", "program.a.b", "označenie"),
        ("\"26.1\"", "\"26.1b\"", "verzia"),
        ("\"26.1\"", "\"\"", "verzia"),
        ("\"26.1\"", "\"0.0\"", "verzia"),
        ("\"26.1\"", "\"..\\\\..\\\\x\"", "verzia"),
        ("https://download", "http://download", "adresa súboru"),
        (
            "download.example.com/a",
            "download.example.com:444/a",
            "adresa súboru",
        ),
        (
            "download.example.com/a",
            "meno@example.com/a",
            "adresa súboru",
        ),
        (
            "download.example.com/a",
            "Download.example.com/a",
            "adresa súboru",
        ),
        ("vzor.exe?x=1", "vzor .exe", "adresa súboru"),
        (
            "https://www.example.com/",
            "https://www.example.com",
            "stránka",
        ),
        ("1650000", "0", "dĺžka"),
        ("1650000", "9000000000", "dĺžka"),
        ("\"disk\": 6", "\"disk\": 0", "miesto na disku"),
        ("\"disk\": 6", "\"disk\": 90000", "miesto na disku"),
        ("Nástroje", "", "časť"),
        (hash, "0123", "odtlačok"),
        ("\"minutes\": 5", "\"minutes\": 0", "limit"),
        ("\"minutes\": 5", "\"minutes\": 61", "limit"),
        ("\"folder\": \"Vzor\"", "\"folder\": \"..\"", "priečinka"),
        (
            "\"folder\": \"Vzor\"",
            "\"folder\": \"a\\\\b\"",
            "priečinka",
        ),
        ("\"folder\": \"Vzor\"", "\"folder\": \"Vzor.\"", "priečinka"),
        (
            "\"folder\": \"Vzor\"",
            "\"folder\": \"Windows Defender\"",
            "priečinka",
        ),
        (
            "\"folder\": \"Vzor\"",
            "\"folder\": \"Zora-1\"",
            "priečinka",
        ),
        ("\"key\": \"Vzor\"", "\"key\": \"a\\\\b\"", "kľúč"),
        (
            "\"name\": \"Vzor\", \"p",
            "\"name\": \" Vzor\", \"p",
            "názov",
        ),
    ] {
        rejected_after(from, to, expected);
    }
    let big = PROGRAM.replace(hash, &hash.to_uppercase());
    rejected(&file(&big), "odtlačok");
}

#[test]
fn every_kind_must_be_silent_and_name_its_target() {
    let inno = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART";
    let kind = |kind: &str, parameters: &str, uninstall: Option<&str>| {
        let uninstall = uninstall.map_or("null".to_owned(), |text| format!("\"{text}\""));
        let text = PROGRAM
            .replace("nullsoft", kind)
            .replace("/S /D={target}", parameters)
            .replace(
                "\"uninstall\": \"/S\"",
                &format!("\"uninstall\": {uninstall}"),
            );
        let codes = format!(r#""key": "{CODE}", "upgrade_code": "{FAMILY}""#);
        let text = match kind {
            "msi" => text.replace("\"key\": \"Vzor\"", &codes),
            _ => text,
        };
        load("vzor.json", &file(&text)).map(|list| list.programs[0].clone())
    };
    let install = format!("{inno} /ALLUSERS /RESTARTEXITCODE=3010");
    let good = format!(r#"{install} /SP- /DIR=\"{{target}}\""#);
    let made = kind("inno", &good, Some(inno)).unwrap();
    let target = r"C:\Program Files\Vzor";
    let expected = format!(r#"{install} /SP- /DIR="{target}""#);
    assert_eq!(made.parameters(target), expected);
    let made = kind("msi", r#"A=1 INSTALLDIR=\"{target}\""#, None).unwrap();
    assert_eq!(
        made.parameters(target),
        format!(r#"A=1 INSTALLDIR="{target}""#)
    );
    assert_eq!(made.file_name(), "vzor-26.1.msi");
    assert_eq!(program().file_name(), "vzor-26.1.exe");
    assert!(kind("exe", "-s -d {target}", Some("-s")).is_ok());
    for part in ["/ALLUSERS ", "/RESTARTEXITCODE=3010 "] {
        for wrong in [
            good.replace(part, ""),
            good.replace(part, &part.replace(' ', "x ")),
        ] {
            assert!(kind("inno", &wrong, Some(inno)).is_err(), "{wrong}");
        }
    }

    for (name, parameters, uninstall) in [
        ("nullsoft", "/D={target}", Some("/S")),
        ("nullsoft", "/S", Some("/S")),
        ("nullsoft", r#"/S /D=\"{target}\""#, Some("/S")),
        ("nullsoft", "/S /D={target} /X", Some("/S")),
        ("nullsoft", "/S /D={target}", Some("")),
        ("nullsoft", "/S /D={target}", None),
        ("nullsoft", "/S /D={target} /D={target}", Some("/S")),
        ("nullsoft", "/S\\u0000 /D={target}", Some("/S")),
        ("inno", r#"/DIR=\"{target}\""#, Some(inno)),
        ("inno", inno, Some(inno)),
        ("inno", good.as_str(), Some("/S")),
        ("msi", r#"/qb INSTALLDIR=\"{target}\""#, None),
        ("msi", "INSTALLDIR={target}", None),
        ("msi", r#"INSTALLDIR=\"{target}\""#, Some("/x")),
        ("exe", "-s", Some("-s")),
    ] {
        assert!(
            kind(name, parameters, uninstall).is_err(),
            "{name} {parameters}"
        );
    }
}

#[test]
fn package_is_known_by_its_codes() {
    let package = |codes: &str| {
        let text = PROGRAM
            .replace("nullsoft", "msi")
            .replace("/S /D={target}", r#"INSTALLDIR=\"{target}\""#)
            .replace("\"uninstall\": \"/S\"", "\"uninstall\": null")
            .replace("\"key\": \"Vzor\"", codes);
        load("vzor.json", &file(&text)).map(|mut list| list.programs.remove(0))
    };
    let both = format!(r#""key": "{CODE}", "upgrade_code": "{FAMILY}""#);
    let program = package(&both).unwrap();
    for wrong in [
        both.replace("333344445555", "33334444555"),
        both.replace(['{', '}'], ""),
        format!(r#""key": "{CODE}""#),
        format!(r#""key": null, "upgrade_code": "{FAMILY}""#),
    ] {
        let found = package(&wrong).unwrap_err();
        assert!(found[0].message.contains("balík MSI"), "{found:?}");
    }
    let codes = format!(r#""key": "Vzor", "upgrade_code": "{FAMILY}""#);
    rejected_after("\"key\": \"Vzor\"", &codes, "balík MSI");

    // Za program od ZORY sa označí iba balík s presným kódom, nech je v rodine ktokoľvek.
    let entry = |key: &str| Entry {
        key: key.to_owned(),
        wow64: false,
    };
    assert!(program.installs(&entry(&CODE.to_lowercase())));
    assert!(!program.installs(&entry(FAMILY)) && !program.installs(&entry("Vzor")));
    assert!(crate::program().installs(&entry("čokoľvek")));
    // Záznam si spoločný kód pamätá, starší ho mať nemusí.
    let text = program.added(None).to_json().unwrap();
    assert_eq!(
        Added::from_json(&text).unwrap().installed,
        program.installed
    );
    let older = text.replace(&format!(r#""upgrade_code":"{FAMILY}","#), "");
    assert_ne!(older, text);
    assert_eq!(
        Added::from_json(&older).unwrap().installed.upgrade_code,
        None
    );
}

#[test]
fn age_warns_then_refuses_and_sooner_without_updates() {
    let mut program = program();
    let day = program.verified.0;
    let mut age = |updates, days: i64| {
        program.updates_itself = updates;
        program.age(Day(u32::try_from(i64::from(day) + days).unwrap()))
    };
    for (updates, warn, stop) in [(true, 90, 180), (false, 60, 120)] {
        let whole = |days: i64| u32::try_from(days).unwrap();
        assert_eq!(age(updates, 0), Age::Fresh);
        assert_eq!(age(updates, warn), Age::Fresh);
        assert_eq!(age(updates, warn + 1), Age::Aging(whole(warn + 1)));
        assert_eq!(age(updates, stop), Age::Aging(whole(stop)));
        assert_eq!(age(updates, stop + 1), Age::Expired(whole(stop + 1)));
        assert_eq!(age(updates, -1), Age::Fresh);
        assert_eq!(age(updates, -2), Age::WrongClock);
    }
    assert!(Age::WrongClock.refuses() && Age::Expired(1).refuses() && !Age::Aging(1).refuses());
    assert_eq!(program.age(Day(u32::MAX)), Age::Expired(u32::MAX - day));
}

#[test]
fn versions_are_compared_by_numbers() {
    let mut program = program();
    for (ours, theirs, expected) in [
        ("26.1", Some("26.1"), Presence::Same),
        ("26.1", Some("26.01.00.0"), Presence::Same),
        ("26.1.0", Some("26.1"), Presence::Same),
        ("9.10", Some("9.9"), Presence::Older),
        ("26.1", Some("26.0.9"), Presence::Older),
        ("26.1", Some("26.1.0.1000"), Presence::Newer),
        ("26.1", Some("100"), Presence::Newer),
        ("26.1", Some("26.1 (x64)"), Presence::Unclear),
        ("26.1", Some(""), Presence::Unclear),
        ("26.1", Some("26.1.99999999999"), Presence::Unclear),
        ("26.1", Some("+26.1"), Presence::Unclear),
        ("26.1", None, Presence::Unclear),
    ] {
        program.version = ours.to_owned();
        assert_eq!(program.compare(theirs), expected, "{ours} {theirs:?}");
    }
    assert_eq!(program.presence(None), Presence::Missing);
    // Staršia verzia sa ohlási, nie zamlčí.
    assert!(program.describe_present(Some("25")).contains("neprepisuje"));
    program.updates_itself = true;
    assert!(program.describe_present(Some("25")).contains("sám"));
}

#[test]
fn similar_name_is_another_program() {
    let by_name = Identity {
        key: None,
        upgrade_code: None,
        name: "7-Zip".to_owned(),
    };
    for (name, expected) in [
        (Some("7-Zip"), true),
        (Some("7-Zip 26.01 (x64)"), true),
        (Some("7-Zip (x64)"), true),
        (Some("7-Zip ZS 1.5"), false),
        (Some("7-Zip-doplnok"), false),
        (Some("Moje 7-Zip"), false),
        (Some("7-Zip "), false),
        (None, false),
    ] {
        assert_eq!(by_name.matches("x", name), expected, "{name:?}");
    }
    let by_key = Identity {
        key: Some("Vzor_is1".to_owned()),
        ..by_name
    };
    assert!(by_key.matches("VZOR_IS1", None) && !by_key.matches("Vzor", None));
}

#[test]
fn uninstaller_must_lie_in_the_folder_of_the_program() {
    let roots = [
        r"C:\Program Files".to_owned(),
        r"C:\Program Files (x86)".to_owned(),
    ];
    let find = |command: &str| uninstaller(command, &roots, "Vzor");
    let path = r"C:\Program Files\Vzor\uninstall.exe";
    for command in [
        path,
        r#""C:\Program Files\Vzor\uninstall.exe""#,
        r#""C:\Program Files\Vzor\uninstall.exe" /S _?=C:\inde"#,
        r"C:\Program Files\Vzor\uninstall.exe /allusers",
    ] {
        assert_eq!(find(command).as_deref(), Some(path), "{command}");
    }
    let other = r"c:\program files (X86)\VZOR\bin\Un.EXE";
    assert_eq!(find(other).as_deref(), Some(other));
    for command in [
        "",
        "\"",
        ".exe",
        r"C:\Program Files\uninstall.exe",
        r"C:\Program Files\Iny\uninstall.exe",
        r"C:\Program Files\Vzor\..\Iny\uninstall.exe",
        r"C:\Program Files\Vzor\..\..\Users\Public\uninstall.exe",
        r"C:\Program Files\Vzor\\uninstall.exe",
        r"C:\Program Files\Vzor.\uninstall.exe",
        r"C:\Program Files\Vzor\a.exe:b.exe",
        r"C:\Program Files\Vzor/uninstall.exe",
        r"C:\Program FilesVzor\uninstall.exe",
        r"C:\Users\Public\uninstall.exe",
        r"\\server\adresar\Vzor\uninstall.exe",
        r"C:\Program Files\Vzor\uninstall.cmd",
        r#""C:\Program Files\Vzor\uninstall.exe"#,
        r"rundll32.exe C:\Program Files\Vzor\uninstall.dll",
        r"MsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}",
    ] {
        assert_eq!(find(command), None, "{command}");
    }
}

#[test]
fn place_of_a_program_is_its_own_folder() {
    let roots = [r"C:\Program Files".to_owned()];
    let is_in = |uninstall: Option<&str>, location: Option<&str>| {
        let found = Found {
            entry: None,
            version: None,
            uninstall: uninstall.map(ToOwned::to_owned),
            location: location.map(ToOwned::to_owned),
            msi: false,
        };
        found.is_in(&roots, "Vzor")
    };
    assert!(is_in(Some(r"C:\Program Files\Vzor\un.exe"), None));
    for place in [
        r"C:\Program Files\Vzor",
        r"C:\Program Files\Vzor\",
        r"c:\program files\VZOR\bin",
        r#""C:\Program Files\Vzor\""#,
    ] {
        assert!(is_in(Some("MsiExec.exe /X{0}"), Some(place)), "{place}");
    }
    assert!(!is_in(None, None));
    for place in [
        "",
        r"C:\Program Files",
        r"C:\Program Files\Vzor 2",
        r"C:\Program Files\Vzor\..\Iny",
        r"C:\Inde\Vzor",
    ] {
        assert!(!is_in(Some(r"C:\Inde\Vzor\un.exe"), Some(place)), "{place}");
    }
}

#[test]
fn package_code_is_taken_only_from_an_installer_key() {
    let found = |key: &str, msi| Found {
        entry: Some(Entry {
            key: key.to_owned(),
            wow64: false,
        }),
        version: None,
        uninstall: None,
        location: None,
        msi,
    };
    let code = "0A1B2C3D-0000-1111-2222-333344445555";
    let key = format!("{{{code}}}");
    assert_eq!(found(&key, true).msi_code(), Some(code));
    assert_eq!(found(&key, false).msi_code(), None);
    for wrong in [
        "Vzor",
        code,
        "{x}",
        "{0A1B2C3D-0000-1111-2222-333344445555} /i x",
    ] {
        assert_eq!(found(wrong, true).msi_code(), None, "{wrong}");
    }
}

#[test]
fn record_of_an_added_program_is_read_strictly() {
    let entry = Entry {
        key: "Vzor".to_owned(),
        wow64: true,
    };
    let added = program().added(Some(entry));
    let text = added.to_json().unwrap();
    assert_eq!(Added::from_json(&text), Ok(added));
    let started = program().added(None);
    assert_eq!(Added::from_json(&started.to_json().unwrap()), Ok(started));
    for wrong in [
        "",
        "{}",
        &text.replace("\"format\":1", "\"format\":2"),
        &text.replace("\"wow64\"", "\"wow\""),
        &text.replace("\"entry\"", "\"kluc\""),
        &text.replace("\"name\"", "\"x\":1,\"name\""),
    ] {
        assert!(Added::from_json(wrong).is_err(), "{wrong}");
    }
}
