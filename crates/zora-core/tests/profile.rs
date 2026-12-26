//! Profil: tam a späť, a všetko, čo v cudzom súbore môže byť zle.

use zora_core::catalog::{Setting, embedded};
use zora_core::choice::Choice;
use zora_core::profile::{Address, Loaded, Profile, Theme, check_name};

const EXAMPLE: &str = include_str!("../../../Zora.priklad.json");

fn catalog() -> Vec<Setting> {
    embedded().unwrap().settings
}

fn read(text: &str) -> Result<Loaded, String> {
    Profile::read(text.as_bytes(), &catalog(), &[])
}

/// Profil s jedinou voľbou alebo iným obsahom zoznamu.
fn with(entries: &str) -> Result<Loaded, String> {
    read(&format!(r#"{{"format":1,"volby":[{entries}]}}"#))
}

/// Celý katalóg s vyplnenými textami, z protichodných volieb iba prvá.
fn everything() -> Profile {
    let settings = catalog().into_iter().filter(|s| s.excludes.is_empty());
    let choices = settings.map(|setting| Choice {
        text: setting.field().map(|field| field.example.clone()),
        id: setting.id,
    });
    Profile {
        look: Some("tiles".to_owned()),
        theme: Some(Theme::Night),
        choices: choices.collect(),
        drive: Some(address("S", r"\\server\adresar\dokumenty", "Žofia")),
        diary: Some(false),
        updates: Some(false),
    }
}

fn address(letter: &str, path: &str, user: &str) -> Address {
    Address {
        letter: letter.to_owned(),
        path: path.to_owned(),
        user: user.to_owned(),
    }
}

#[test]
fn profile_survives_the_way_there_and_back() {
    let catalog = catalog();
    for profile in [everything(), Profile::default()] {
        let text = profile.to_json(&catalog, &[]).unwrap();
        let loaded = read(&text).unwrap();
        assert_eq!((loaded.profile, loaded.unknown.len()), (profile, 0));
        // Poznámkový blok pridá značku kódovania a konce riadkov Windows
        let edited = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        assert!(read(&edited).is_ok());
    }
}

/// Bežné profily majú stále prvú verziu formátu, takže platia staršie súbory aj staršia ZORA.
#[test]
fn only_a_profile_that_needs_it_has_a_newer_format() {
    let catalog = catalog();
    let field = |name: &str, value: Option<bool>| {
        value.map_or(String::new(), |value| format!("  \"{name}\": {value},\n"))
    };
    for (diary, updates, format) in [
        (None, None, 1),
        (Some(false), None, 2),
        (Some(true), None, 2),
        (None, Some(false), 3),
        (Some(false), Some(true), 3),
    ] {
        let profile = Profile {
            diary,
            updates,
            ..Profile::default()
        };
        let text = profile.to_json(&catalog, &[]).unwrap();
        let fields = field("dennik", diary) + &field("nova_verzia", updates);
        let expected = format!("{{\n  \"format\": {format},\n{fields}  \"volby\": []\n}}\n");
        assert_eq!(text, expected);
        assert_eq!(read(&text).unwrap().profile, profile);
    }
}

#[test]
fn file_is_readable_by_a_human() {
    let small = Profile {
        theme: Some(Theme::Day),
        choices: vec![Choice {
            id: "pocitac.nazov-disku".to_owned(),
            text: Some("Žltý disk".to_owned()),
        }],
        ..Profile::default()
    };
    let expected = r#"{
  "format": 1,
  "rezim": "den",
  "volby": [
    {
      "id": "pocitac.nazov-disku",
      "text": "Žltý disk"
    }
  ]
}
"#;
    assert_eq!(small.to_json(&catalog(), &[]).unwrap(), expected);
}

#[test]
fn example_in_the_repository_is_exactly_what_zora_writes() {
    let loaded = read(EXAMPLE).unwrap();
    assert!(loaded.unknown.is_empty());
    assert_eq!(loaded.profile.to_json(&catalog(), &[]).unwrap(), EXAMPLE);
}

#[test]
fn unknown_setting_from_a_newer_version_is_left_out_and_told() {
    let newer =
        r#"{"id":"konto.nova-volba","pismeno":"S","cesta":"\\\\server\\adresar","pripojit":true}"#;
    let loaded = with(&format!(r#"{{"id":"konto.pripony-suborov"}},{newer}"#)).unwrap();
    assert_eq!(loaded.unknown, [(2, "konto.nova-volba".to_owned())]);
    assert!(loaded.left_out().unwrap().ends_with("nepozná: č. 2."));
    assert_eq!(loaded.profile.choices.len(), 1);
    // dvakrát byť nesmie ani neznáma
    assert!(with(&format!("{newer},{newer}")).is_err());
}

#[test]
fn network_drive_keeps_its_address_but_never_a_password() {
    let drive = r#"{"id":"konto.sietovy-disk","pismeno":"s","cesta":"\\\\server\\adresar\\"}"#;
    let loaded = with(drive).unwrap().profile;
    // upravené rovnako ako v okne: veľké písmeno, bez lomky na konci
    assert_eq!(loaded.drive, Some(address("S", r"\\server\adresar", "")));
    let expected = r#"    {
      "id": "konto.sietovy-disk",
      "pismeno": "S",
      "cesta": "\\\\server\\adresar",
      "meno": "Žofia"
    }"#;
    let named = loaded.with_drive(Some(address("S:", r"\\server\adresar", "Žofia")));
    assert!(named.unwrap_err().contains("písmeno"));
    let named = with(drive).unwrap().profile;
    let named = named.with_drive(Some(address("S", r" \\server\adresar ", "Žofia")));
    let text = named.unwrap().to_json(&catalog(), &[]).unwrap();
    assert!(text.contains(expected), "{text}");

    for (fields, reason) in [
        ("", "písmeno alebo cesta"),
        (r#","pismeno":"S""#, "písmeno alebo cesta"),
        (
            r#","pismeno":"C","cesta":"\\\\server\\adresar""#,
            "písmeno disku",
        ),
        (r#","pismeno":"S","cesta":"C:\\tajne-7""#, "cesta v profile"),
        (
            r#","pismeno":"S","cesta":"\\\\server\\adresar","meno":"a|tajne-7""#,
            "meno v profile",
        ),
        (
            r#","pismeno":"S","cesta":"\\\\server\\adresar","meno":7"#,
            "zlú hodnotu",
        ),
        (
            r#","pismeno":"S","cesta":"\\\\server\\adresar","text":"x""#,
            "text k nej",
        ),
        (
            r#","pismeno":"S","cesta":"\\\\server\\adresar","port":"1""#,
            "nepatrí",
        ),
    ] {
        let entry = format!(r#"{{"id":"konto.sietovy-disk"{fields}}}"#);
        let problem = with(&entry).unwrap_err();
        assert!(
            problem.contains(reason) && !problem.contains("tajne"),
            "{fields}: {problem}"
        );
    }
    let foreign = r#"{"id":"konto.pripony-suborov","pismeno":"S"}"#;
    assert!(with(foreign).unwrap_err().contains("nepatrí"));
    // disk bez vybranej voľby sa nezapíše
    let alone = Profile::default().with_drive(Some(address("S", r"\\server\adresar", "")));
    assert!(alone.unwrap().to_json(&catalog(), &[]).is_err());
}

#[test]
fn password_is_never_accepted_nor_written() {
    for field in [
        "heslo",
        "Heslo k disku",
        "HESLA",
        "password",
        "Pass-Word",
        "user_passwd",
        "pwd",
        "PIN",
    ] {
        let entry = format!(r#"{{"id":"konto.sietovy-disk","{field}":"tajne-7"}}"#);
        let top = format!(r#"{{"format":2,"{field}":"tajne-7","volby":[]}}"#);
        let deep =
            format!(r#"{{"format":1,"volby":[{{"id":"a.b","x":[{{"{field}":"tajne-7"}}]}}]}}"#);
        for result in [with(&entry), read(&top), read(&deep)] {
            let problem = result.unwrap_err();
            assert!(problem.contains("pole na heslo"), "{problem}");
            assert!(!problem.contains("tajne-7"));
        }
    }
    // názov poľa zapísaný inak je stále ten istý
    let escaped = with(r#"{"id":"a.b","\u0068eslo":"x"}"#).unwrap_err();
    assert!(escaped.contains("pole na heslo"));

    let text = everything()
        .to_json(&catalog(), &[])
        .unwrap()
        .to_lowercase();
    assert!(!text.contains("hesl") && !text.contains("passw"));
}

#[test]
fn wrong_file_is_refused_with_a_reason() {
    for (text, reason) in [
        ("", "prázdny"),
        (" \r\n", "prázdny"),
        ("{", "platný JSON"),
        ("nie som json", "platný JSON"),
        ("[]", "nie je profil"),
        ("7", "nie je profil"),
        ("{}", "nie je profil"),
        (r#"{"format":"1","volby":[]}"#, "nie je profil"),
        (r#"{"format":0,"volby":[]}"#, "nie je profil"),
        (r#"{"format":4,"nove":1}"#, "novšej ZORY"),
        (r#"{"format":2,"volby":[],"dennik":"nie"}"#, "zlú hodnotu"),
        (r#"{"format":3,"volby":[],"nova_verzia":0}"#, "zlú hodnotu"),
        (r#"{"format":1}"#, "niečo chýba"),
        (r#"{"format":1,"volby":[],"prikaz":"x"}"#, "nepatrí"),
        (r#"{"format":1,"volby":[],"volby":[]}"#, "opakuje"),
        (r#"{"format":1,"format":1,"volby":[]}"#, "opakuje"),
        (r#"{"format":1,"volby":{}}"#, "zlú hodnotu"),
        (r#"{"format":1,"volby":[],"rezim":"ráno"}"#, "zlú hodnotu"),
        (r#"{"format":1,"volby":[],"vzhlad":"../x"}"#, "vzhľadu"),
        (r#"{"format":1,"volby":[],"vzhlad":""}"#, "vzhľadu"),
    ] {
        let problem = read(text).unwrap_err();
        assert!(problem.contains(reason), "{text}: {problem}");
    }
    let utf16: Vec<u8> = EXAMPLE.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let problem = Profile::read(&*utf16, &catalog(), &[]).unwrap_err();
    assert!(problem.contains("JSON") || problem.contains("UTF-8"));
}

#[test]
fn settings_that_exclude_each_other_refuse_the_whole_profile() {
    let [screen, sleep] = ["obrazovka-spanok", "spanok-v-sieti"];
    let entry = |id: &str| format!(r#"{{"id":"pocitac.{id}"}}"#);
    for one in [screen, sleep] {
        assert_eq!(with(&entry(one)).unwrap().profile.choices.len(), 1);
    }
    for [first, second] in [[screen, sleep], [sleep, screen]] {
        let both = format!("{}, {}", entry(first), entry(second));
        assert!(with(&both).unwrap_err().contains("vylučujú"));
    }
    // Ani okno taký profil neuloží.
    let choices = [screen, sleep].map(|id| Choice {
        id: format!("pocitac.{id}"),
        text: None,
    });
    let both = Profile {
        choices: choices.into(),
        ..Profile::default()
    };
    assert!(
        both.to_json(&catalog(), &[])
            .unwrap_err()
            .contains("vylučujú")
    );
}

#[test]
fn wrong_setting_refuses_the_whole_profile() {
    let zone = r#"{"id":"pocitac.casove-pasmo"}"#;
    for (entries, reason) in [
        (format!("{zone},{zone}"), "č. 2 je v profile druhýkrát"),
        (
            r#"{"id":"pocitac.casove-pasmo","text":"UTC"}"#.to_owned(),
            "nepatrí",
        ),
        (
            r#"{"id":"pocitac.casove-pasmo","hodnota":1}"#.to_owned(),
            "nepatrí",
        ),
        (r#"{"id":"pocitac.skupina"}"#.to_owned(), "chýba jej"),
        (
            r#"{"id":"pocitac.skupina","text":"MOJA SKUPINA"}"#.to_owned(),
            "nespĺňa pravidlá. ",
        ),
        (
            r#"{"id":"pocitac.nazov","text":"PC-01 & del"}"#.to_owned(),
            "nespĺňa pravidlá. ",
        ),
        (
            r#"{"id":"pocitac.skupina","text":7}"#.to_owned(),
            "zlú hodnotu",
        ),
        (
            r#"{"id":"pocitac.skupina","text":"A","text":"B"}"#.to_owned(),
            "opakuje",
        ),
        (r#"{"id":"C:\\Windows\\x.exe"}"#.to_owned(), "zlú hodnotu"),
        (
            format!(r#"{{"id":"{}.x"}}"#, "a".repeat(100)),
            "zlú hodnotu",
        ),
        (r#"{"text":"SKUPINA"}"#.to_owned(), "niečo chýba"),
        (r#""pocitac.casove-pasmo""#.to_owned(), "zlú hodnotu"),
    ] {
        let problem = with(&entries).unwrap_err();
        assert!(problem.contains(reason), "{entries}: {problem}");
    }
}

/// Chyba povie, čo je zle a kde, ale nič z obsahu neukáže: súbor mohol byť čokoľvek.
#[test]
fn content_of_a_wrong_file_is_never_repeated() {
    for wrong in [
        "tajne-7",
        r#""tajne-7""#,
        r#"{"tajne-7":1}"#,
        r#"{"format":1,"volby":[],"tajne-7":1}"#,
        r#"{"format":1,"volby":[],"vzhlad":"tajne-7"}"#,
        r#"{"format":1,"volby":[],"rezim":"tajne-7"}"#,
        r#"{"format":1,"volby":[{"id":"tajne-7"}]}"#,
        r#"{"format":1,"volby":[{"id":"a.tajne-7"},{"id":"a.tajne-7"}]}"#,
        r#"{"format":1,"volby":[{"id":"pocitac.skupina","text":"č tajne-7"}]}"#,
        r#"{"format":1,"volby":[{"id":"pocitac.skupina","tajne-7":1}]}"#,
        r#"{"format":1,"volby":[{"id":"pocitac.casove-pasmo","text":"tajne-7"}]}"#,
    ] {
        let problem = read(wrong).unwrap_err();
        assert!(!problem.contains("tajne"), "{problem}");
    }
    let newer = with(r#"{"id":"a.tajne-7"}"#).unwrap();
    assert!(!newer.left_out().unwrap().contains("tajne"));
}

#[test]
fn huge_and_deep_files_are_refused() {
    let zeros = std::io::repeat(b' ');
    assert!(
        Profile::read(zeros, &catalog(), &[])
            .unwrap_err()
            .contains("priveľký")
    );
    let deep = format!(r#"{{"format":1,"volby":{}"#, "[".repeat(50_000));
    assert!(read(&deep).is_err());
    let many: Vec<_> = (0..3000).map(|n| format!(r#"{{"id":"a.x{n}"}}"#)).collect();
    assert_eq!(with(&many.join(",")).unwrap().unknown.len(), 3000);
}

#[test]
fn only_a_choice_from_the_catalog_can_be_written() {
    for (id, text) in [
        ("vymyslena.volba", None),
        ("pocitac.nazov", None),
        ("pocitac.nazov", Some("PC 01")),
        ("pocitac.casove-pasmo", Some("UTC")),
    ] {
        let profile = Profile {
            choices: vec![Choice {
                id: id.to_owned(),
                text: text.map(ToOwned::to_owned),
            }],
            ..Profile::default()
        };
        assert!(profile.to_json(&catalog(), &[]).is_err(), "{id}");
    }
}

/// Náhodne poškodený súbor nikdy nespadne, a čo prejde, je znova platný výber.
#[test]
fn damaged_files_never_break_anything() {
    // vlastný generátor (xorshift), aby sa každý beh dal zopakovať
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |end: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % end as u64) as usize
    };
    let catalog = catalog();
    let whole = everything().to_json(&catalog, &[]).unwrap().into_bytes();
    let mut passed = 0;
    for round in 0..20_000 {
        let bytes = if round % 4 == 0 {
            (0..next(200)).map(|_| next(256) as u8).collect()
        } else {
            let mut bytes = if round % 2 == 0 {
                EXAMPLE.as_bytes().to_vec()
            } else {
                whole.clone()
            };
            for _ in 0..=next(3) {
                let place = next(bytes.len());
                match next(4) {
                    0 => bytes[place] = next(256) as u8,
                    1 => bytes[place] ^= 1 << next(8),
                    2 => bytes.truncate(place + 1),
                    _ => drop(bytes.remove(place)),
                }
                bytes.push(b'\n');
            }
            bytes
        };
        if let Ok(loaded) = Profile::read(&*bytes, &catalog, &[]) {
            assert!(loaded.profile.to_json(&catalog, &[]).is_ok());
            passed += 1;
        }
    }
    assert!(passed > 0, "skúška nemá čo overiť");
}

#[test]
fn profile_name_is_never_a_path() {
    for good in [
        "Zora",
        "Dielňa 2",
        "a",
        "Žltá_miestnosť-1",
        "COM",
        "COM10",
        "nulka",
        &"a".repeat(40),
    ] {
        assert_eq!(check_name(good), Ok(()), "{good}");
    }
    for bad in [
        "",
        " ",
        " a",
        "a ",
        ".",
        "..",
        "a.json",
        "../a",
        r"..\a",
        "a/b",
        r"C:\a",
        "C:a",
        r"\\server\adresar",
        "a\0",
        "a\n",
        "a\u{202e}b",
        "a\u{301}",
        "Zorа",
        "a:b",
        "a*",
        "%TEMP%",
        "$a",
        "nul",
        "CON",
        "Aux",
        "com1",
        "LPT9",
        "COM¹",
        &"a".repeat(41),
    ] {
        assert!(check_name(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn programs_and_apps_are_saved_by_their_id_alone() {
    let others = [("program.vzor", "Vzor"), ("aplikacia.vzor", "Hra")];
    for (id, name) in others {
        let profile = |entry: &str| {
            let text = format!(r#"{{ "format": 1, "volby": [{{ "id": "{id}"{entry} }}] }}"#);
            Profile::read(text.as_bytes(), &catalog(), &others)
        };
        let loaded = profile("").unwrap();
        assert!(loaded.unknown.is_empty() && loaded.profile.choices.len() == 1);
        let text = loaded.profile.to_json(&catalog(), &others).unwrap();
        assert!(text.contains(id) && !text.contains(name));
        for wrong in [
            r#", "text": "/D=C:\\inde""#,
            r#", "cesta": "x""#,
            r#", "adresa": "x""#,
        ] {
            let problem = profile(wrong).unwrap_err();
            assert!(
                problem.contains("nepatrí") && problem.contains(name),
                "{wrong}"
            );
        }
        // Čo táto verzia nepozná, sa vynechá a povie sa to.
        let other = Profile::read(text.as_bytes(), &catalog(), &[]).unwrap();
        assert!(other.left_out().is_some() && other.profile.choices.is_empty());
    }
}

/// Názvy programov po štarte sú v profile tak, ako ich má Windows; či na počítači sú, rieši až beh.
#[test]
fn startup_programs_are_kept_by_name() {
    let id = |id: &str| serde_json::to_string(id).unwrap();
    let entry = |name: &str| format!(r#"{{"id":{}}}"#, id(name));
    let names = [r"konto.run:C:\Žltý\kôň", "pocitac.priecinok:Odkaz.lnk"];
    let loaded = with(&names.map(entry).join(",")).unwrap();
    assert!(loaded.unknown.is_empty());
    let ids: Vec<_> = loaded.profile.choices.iter().map(|own| &own.id).collect();
    assert_eq!(ids, names);
    let text = loaded.profile.to_json(&catalog(), &[]).unwrap();
    assert_eq!(read(&text).unwrap(), loaded);

    for wrong in [
        "konto.run:",
        "konto.runonce:X",
        "konto.run:a\u{202e}b",
        "konto.run: a",
    ] {
        assert!(with(&entry(wrong)).is_err(), "{wrong}");
    }
    assert!(with(&[entry("konto.run:X"), entry("konto.run:X")].join(",")).is_err());
    // Chyba povie, kde je, nie čo v súbore stojí.
    let secret = with(r#"{"id":"konto.run:Tajné","text":"a"}"#).unwrap_err();
    assert!(secret.contains("Program po štarte (voľba č. 1)") && !secret.contains("Tajné"));
}

/// Odkazy majú v profile vlastné pole, ktoré prečíta aj človek. Verzia formátu sa kvôli nim nemení.
#[test]
fn links_have_a_field_of_their_own() {
    let text = r#"{"priecinok":"Moje \"odkazy\"","zoznam":[{"nazov":"Počasie","adresa":"https://example.com/a?b=1&c=2"}],"nahradit":true}"#;
    let choice = |id: &str, text: &str| Choice {
        id: id.to_owned(),
        text: Some(text.to_owned()),
    };
    let choices = vec![
        choice("pocitac.odkazy", text),
        choice("pocitac.domovska-stranka", "https://example.org"),
    ];
    let profile = Profile {
        choices,
        ..Profile::default()
    };
    let written = profile.to_json(&catalog(), &[]).unwrap();
    let value: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(value["format"], 1);
    let links = &value["volby"][0]["odkazy"];
    assert_eq!(links["zoznam"][0]["nazov"], "Počasie");
    assert_eq!(value["volby"][0].get("text"), None);
    assert_eq!(value["volby"][1]["text"], "https://example.org");
    assert_eq!(read(&written).unwrap().profile, profile);

    let links = r#""odkazy":{"priecinok":"A","zoznam":[{"nazov":"a","adresa":"ADRESA"}]}"#;
    let good = links.replace("ADRESA", "https://example.com");
    for (entry, part) in [
        (
            r#"{"id":"pocitac.odkazy"}"#.to_owned(),
            "chýba jej v profile pole",
        ),
        (
            r#"{"id":"pocitac.odkazy","text":"a"}"#.to_owned(),
            "ktoré k nej nepatrí",
        ),
        (
            format!(r#"{{"id":"pocitac.odkazy","text":"a",{good}}}"#),
            "ktoré k nej nepatrí",
        ),
        (
            format!(r#"{{"id":"pocitac.casove-pasmo",{good}}}"#),
            "ktoré k nej nepatrí",
        ),
        (
            format!(
                r#"{{"id":"pocitac.odkazy",{}}}"#,
                links.replace("ADRESA", "file:tajne")
            ),
            "Odkaz č. 1: adresa sa musí začínať",
        ),
        (
            r#"{"id":"pocitac.domovska-stranka","text":"tajne"}"#.to_owned(),
            "Adresa sa musí začínať",
        ),
        (
            r#"{"id":"pocitac.odkazy","odkazy":["a"]}"#.to_owned(),
            "má zlú hodnotu",
        ),
    ] {
        let problem = with(&entry).unwrap_err();
        assert!(
            problem.contains(part) && !problem.contains("tajne"),
            "{entry}: {problem}"
        );
    }
    assert!(with(&format!(r#"{{"id":"pocitac.odkazy",{good}}}"#)).is_ok());
    // Voľba z novšej ZORY s takým poľom sa iba vynechá.
    assert_eq!(
        with(&format!(r#"{{"id":"nova.volba",{good}}}"#))
            .unwrap()
            .unknown
            .len(),
        1
    );
}
