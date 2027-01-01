//! Podpísaný zoznam: čo sa prijme a čo nie, so skutočnými podpismi.

use std::collections::BTreeMap;
use std::io::{self, Read};

use serde::Deserialize;
use zora_core::programs::Day;
use zora_core::release::{Architecture, Release, Version, newer};
use zora_core::signed::{Content, Digest, Keys, MAX_LIST, Refusal, SIGNATURE_SIZE, open};
use zora_sign::dvojpodpis::{self, SKUSOBNE_KLUCE};

#[path = "parts/signer.rs"]
mod signer;

use signer::{Plain, Signer, digest, keys_file, pair, text};

/// Kľúče, ktorým táto ZORA verí.
fn trusted() -> Keys {
    let (main, backup) = pair();
    let keys = Keys::parse(&keys_file(main.public(), backup.public())).unwrap();
    assert_eq!(keys.as_slice().len(), 2);
    keys
}

const PROGRAM: &[u8] = b"obsah programu";

/// Zoznam vydania 0.2.0.
fn list() -> String {
    format!(
        r#"{{
  "format": 1,
  "druh": "zora-vydanie",
  "vydane": "2026-12-23",
  "verzia": "0.2.0",
  "subory": [
    {{ "nazov": "Zora.exe", "architektura": "x64", "velkost": {}, "sha256": "{}" }}
  ]
}}
"#,
        PROGRAM.len(),
        text(&digest(PROGRAM))
    )
}

const RUNNING: Version = Version([0, 1, 9]);

/// Prijatie zoznamu tak, ako ho urobí ZORA 0.1.9, ktorá ešte žiadny nevidela.
fn accept(list: &[u8], signature: &[u8]) -> Result<Release, Refusal> {
    newer(&trusted(), list, signature, RUNNING, None)
}

/// Prijatie zmeneného zoznamu, ktorý je riadne podpísaný.
#[track_caller]
fn signed(from: &str, to: &str) -> Result<Release, Refusal> {
    let list = list();
    assert!(list.contains(from), "v zozname chýba {from}");
    let list = list.replacen(from, to, 1);
    accept(list.as_bytes(), pair().0.sign(list.as_bytes()).as_bytes())
}

#[track_caller]
fn refused(list: &[u8], signature: &[u8]) {
    assert_eq!(accept(list, signature), Err(Refusal::BadSignature));
}

#[test]
fn either_pair_is_enough() {
    let list = list();
    let (main, backup) = pair();
    for (signer, index) in [(main, 0), (backup, 1)] {
        let signature = signer.sign(list.as_bytes());
        assert_eq!(signature.len(), SIGNATURE_SIZE);
        let release = accept(list.as_bytes(), signature.as_bytes()).unwrap();
        assert_eq!(release.version, Version([0, 2, 0]));
        assert_eq!(release.date, Day(20810));
        assert_eq!(release.files[0].architecture, Architecture::X64);
        assert_eq!(release.files[0].check(&Plain, PROGRAM), Ok(()));
        let keys = trusted();
        let found = keys.signer::<Release>(list.as_bytes(), signature.as_bytes());
        assert_eq!(found, Some(&keys.as_slice()[index]));
    }
}

#[test]
fn halves_of_two_pairs_are_not_a_signature() {
    let list = list().into_bytes();
    let parts = |signer: &Signer| dvojpodpis::rozober(&signer.sign(&list)).unwrap();
    let (main, backup) = pair();
    let ((p384, slhdsa), (other_p384, other_slhdsa)) = (parts(main), parts(backup));
    for mixed in [
        dvojpodpis::do_textu(&p384, &other_slhdsa),
        dvojpodpis::do_textu(&other_p384, &slhdsa),
        // jeden z podpisov chýba
        dvojpodpis::do_textu(&p384, &[0; 7856]),
        dvojpodpis::do_textu(&[0; 96], &slhdsa),
    ] {
        assert_eq!(mixed.len(), SIGNATURE_SIZE);
        refused(&list, mixed.as_bytes());
    }
}

/// SLH-DSA smie byť v oboch dvojiciach rovnaký. Rozhodujúci ostáva podpis P-384.
#[test]
fn shared_second_key_does_not_weaken_the_first() {
    let list = list().into_bytes();
    let (main, backup) = pair();
    let foreign = Signer::new();
    let shared = |first: &Signer| (first.public().0, main.public().1);
    let keys = Keys::parse(&keys_file(main.public(), shared(backup))).unwrap();
    let (_, slhdsa) = dvojpodpis::rozober(&main.sign(&list)).unwrap();
    let with = |signer: &Signer| {
        let (p384, _) = dvojpodpis::rozober(&signer.sign(&list)).unwrap();
        let signature = dvojpodpis::do_textu(&p384, &slhdsa);
        newer(&keys, &list, signature.as_bytes(), RUNNING, None).map(|_| ())
    };
    assert_eq!(with(main), Ok(()));
    assert_eq!(with(backup), Ok(()));
    assert_eq!(with(&foreign), Err(Refusal::BadSignature));
}

#[test]
fn without_keys_nothing_is_valid() {
    let empty = || (String::new(), String::new());
    let unset = Keys::parse(&keys_file(empty(), empty())).unwrap();
    assert!(unset.as_slice().is_empty());
    let list = list();
    let signature = pair().0.sign(list.as_bytes());
    for signature in [signature.as_str(), ""] {
        let result = newer(&unset, list.as_bytes(), signature.as_bytes(), RUNNING, None);
        assert_eq!(result, Err(Refusal::NoKeys));
    }
}

#[test]
fn any_changed_missing_or_added_byte_breaks_the_signature() {
    let list = list().into_bytes();
    let signature = pair().0.sign(&list).into_bytes();
    for index in 0..list.len() {
        let mut changed = list.clone();
        changed[index] ^= 1;
        refused(&changed, &signature);
        refused(&list[..index], &signature);
    }
    refused(&[&list, b" ".as_slice()].concat(), &signature);
    // Prvé dva riadky po bajtoch, dlhý tretí vzorkou a jeho koniec zasa celý.
    let last = signature.len() - 1;
    for index in (0..260)
        .chain((260..last).step_by(41))
        .chain(last - 8..=last)
    {
        let mut changed = signature.clone();
        changed[index] ^= 1;
        refused(&list, &changed);
        refused(&list, &signature[..index]);
    }
    refused(&list, &signature.to_ascii_uppercase());
}

#[test]
fn signature_file_has_an_exact_shape() {
    let list = list();
    let good = pair().0.sign(list.as_bytes());
    let lines: Vec<&str> = good.lines().collect();
    let [algorithm, p384, slhdsa] = lines[..] else {
        panic!("{}", lines.len());
    };
    let join = |lines: &[&str]| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    assert_eq!(join(&[algorithm, p384, slhdsa]), good);
    for bad in [
        join(&[p384, slhdsa]),
        join(&[algorithm, slhdsa]),
        join(&[algorithm, p384]),
        join(&[algorithm, slhdsa, p384]),
        join(&["alg=ecdsa-p384-sha384", p384, slhdsa]),
        good.trim_end().to_owned(),
        good.replace('=', ": "),
        String::new(),
    ] {
        let result = accept(list.as_bytes(), bad.as_bytes());
        assert!(
            matches!(result, Err(Refusal::BadSignature | Refusal::TooLong)),
            "{bad}"
        );
    }
    // Čokoľvek navyše je dlhšie, než podpis môže byť: konce riadkov z Windows, značka kódovania, druhý
    // podpis za prvým.
    for bad in [
        good.replace('\n', "\r\n"),
        format!("\u{feff}{good}"),
        format!("{good}\n"),
        format!("{good}{good}"),
        format!("# podpis\n{good}"),
    ] {
        let result = accept(list.as_bytes(), bad.as_bytes());
        assert_eq!(result, Err(Refusal::TooLong), "{}", bad.len());
    }
}

#[test]
fn foreign_keys_and_other_purpose_are_refused() {
    let list = list().into_bytes();
    refused(&list, Signer::new().sign(&list).as_bytes());
    for context in ["ZORA programy v1", "ZORA vydanie v2", "ZORA vydanie v"] {
        let signature = pair().0.sign_for(context, &list);
        refused(&list, signature.as_bytes());
    }
}

#[test]
fn too_long_is_refused_before_anything_else() {
    for (size, expected) in [(MAX_LIST, Ok(())), (MAX_LIST + 1, Err(Refusal::TooLong))] {
        let mut list = list();
        list.push_str(&" ".repeat(size - list.len()));
        let signature = pair().0.sign(list.as_bytes());
        let result = accept(list.as_bytes(), signature.as_bytes());
        assert_eq!(result.map(|_| ()), expected);
    }
    let long = [b'x'; SIGNATURE_SIZE + 1];
    assert_eq!(accept(list().as_bytes(), &long), Err(Refusal::TooLong));
    refused(list().as_bytes(), &long[1..]);
}

#[test]
fn content_is_not_read_before_the_signature() {
    let other = pair().0.sign(b"nieco ine");
    for list in ["", "{", r#"{"format": 9}"#, "\u{feff}{}"] {
        refused(list.as_bytes(), other.as_bytes());
    }
}

#[test]
fn only_a_higher_version_is_accepted() {
    for (version, expected) in [
        ("0.1.8", Err(Refusal::NotNewer)),
        ("0.1.9", Err(Refusal::NotNewer)),
        ("0.0.99", Err(Refusal::NotNewer)),
        ("0.1.10", Ok(())),
        ("1.0.0", Ok(())),
    ] {
        let result = signed("0.2.0", version).map(|_| ());
        assert_eq!(result, expected, "{version}");
    }
}

#[test]
fn list_older_than_the_one_already_seen_is_refused() {
    let list = list();
    let signature = pair().0.sign(list.as_bytes());
    for (seen, expected) in [
        ([0, 1, 9], Ok(())),
        ([0, 2, 0], Ok(())),
        ([0, 2, 1], Err(Refusal::OlderList)),
        ([0, 10, 0], Err(Refusal::OlderList)),
    ] {
        let seen = Some(Version(seen));
        let (list, signature) = (list.as_bytes(), signature.as_bytes());
        let result = newer(&trusted(), list, signature, RUNNING, seen);
        assert_eq!(result.map(|_| ()), expected, "{seen:?}");
    }
}

#[test]
fn other_kind_and_newer_format_are_told_apart() {
    assert_eq!(
        signed("zora-vydanie", "zora-programy"),
        Err(Refusal::WrongKind)
    );
    // Budúci formát môže mať aj polia, ktoré táto verzia nepozná.
    assert_eq!(
        signed(r#""format": 1,"#, r#""format": 2, "nove": [],"#),
        Err(Refusal::UnknownFormat)
    );
    assert!(Refusal::UnknownFormat.to_string().contains("stiahni ručne"));
}

#[test]
fn signed_but_wrong_content_is_refused() {
    let file = r#""nazov": "Zora.exe""#;
    let day = r#""vydane": "2026-12-23""#;
    let second = r#"  "subory": [ { "nazov": "Zora.exe", "architektura": "arm64", "velkost": 1, "sha256": ""#;
    let second = format!("{second}{}\" }},", "0".repeat(64));
    let same_processor = second
        .replace("Zora.exe", "Zora-2.exe")
        .replace("arm64", "x64");
    for (from, to) in [
        // opakované, neznáme a chýbajúce pole
        (day, r#""vydane": "2026-12-23", "vydane": "2026-12-24""#),
        (r#""format": 1"#, r#""format": 1, "format": 1"#),
        (r#""druh""#, r#""druh": "zora-vydanie", "druh""#),
        (file, r#""nazov": "Zora.exe", "nazov": "Zora.exe""#),
        (day, r#""vydane": "2026-12-23", "poradie": 1"#),
        (file, r#""nazov": "Zora.exe", "odkaz": "x""#),
        (r#""vydane": "2026-12-23","#, ""),
        // zlý typ a tvar
        (day, r#""vydane": 20810"#),
        ("0.2.0", "0.2"),
        ("2026-12-23", "23. 12. 2026"),
        ("x64", "x86"),
        (r#""sha256": ""#, r#""sha256": "0"#),
        // názov, ktorý by ukázal inam
        ("Zora.exe", "..\\\\Zora.exe"),
        ("Zora.exe", "C:Zora.exe"),
        ("Zora.exe", "Zora.exe.dll"),
        ("Zora.exe", ".exe"),
        // ten istý názov alebo procesor dvakrát
        (r#"  "subory": ["#, &second),
        (r#"  "subory": ["#, &same_processor),
        // iné než čistý JSON
        ("{", "\u{feff}{"),
        ("\n}", "\n}}"),
    ] {
        let result = signed(from, to);
        assert!(
            matches!(result, Err(Refusal::Damaged(_))),
            "{to}: {result:?}"
        );
    }
    let both = second.replace("Zora.exe", "Zora-arm64.exe");
    assert_eq!(
        signed(r#"  "subory": ["#, &both).map(|r| r.files.len()),
        Ok(2)
    );
}

#[test]
fn file_must_be_exactly_the_signed_one() {
    let release = signed("0.2.0", "0.2.0").unwrap();
    let file = &release.files[0];
    for index in 0..PROGRAM.len() {
        let mut changed = PROGRAM.to_vec();
        changed[index] ^= 1;
        assert_eq!(
            file.check(&Plain, changed.as_slice()),
            Err(Refusal::DifferentFile)
        );
        assert_eq!(
            file.check(&Plain, &PROGRAM[..index]),
            Err(Refusal::DifferentFile)
        );
    }
    // Nekonečný súbor sa číta iba po hranicu.
    let endless = PROGRAM.chain(io::repeat(0));
    assert_eq!(file.check(&Plain, endless), Err(Refusal::DifferentFile));
}

/// Budúci zoznam programov: iný obsah, tá istá cesta.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Programs {
    format: u32,
    druh: String,
    poradie: u64,
    plati_do: Day,
    programy: BTreeMap<String, Digest>,
}

impl Content for Programs {
    const KIND: &'static str = "zora-programy";
    const CONTEXT: &'static str = "ZORA programy v1";

    fn check(&self) -> Result<(), &'static str> {
        Ok(())
    }
}

#[test]
fn another_kind_of_list_uses_the_same_path() {
    let list = format!(
        r#"{{ "format": 1, "druh": "zora-programy", "poradie": 3, "plati_do": "2027-03-31",
        "programy": {{ "priklad": "{}" }} }}"#,
        "a".repeat(64)
    );
    let list = list.as_bytes();
    let signature = pair().1.sign_for(Programs::CONTEXT, list);
    let programs: Programs = open(&trusted(), list, signature.as_bytes()).unwrap();
    assert_eq!(programs.plati_do, Day(20908));
    // Za vydanie sa vydávať nemôže, ani keby ho vlastník omylom podpísal ako vydanie.
    refused(list, signature.as_bytes());
    let mistaken = pair().1.sign(list);
    let result = accept(list, mistaken.as_bytes());
    assert_eq!(result, Err(Refusal::WrongKind));
}

#[test]
fn versions_have_one_spelling() {
    let version = |text: &str| Version::try_from(text.to_owned()).ok();
    assert_eq!(version("1.20.3"), Some(Version([1, 20, 3])));
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4.5",
        "1.2.3-beta",
        "v1.2.3",
        "01.2.3",
        "1.2.",
        "1.+2.3",
        "1.2.4294967296",
    ] {
        assert_eq!(version(bad), None, "{bad}");
    }
}

#[test]
fn keys_are_both_pairs_or_none() {
    let key = |first: &str, second: &str| (format!("04{}", first.repeat(96)), second.repeat(32));
    let (a, b) = (key("a1", "c3"), key("b2", "d4"));
    let none = || (String::new(), String::new());
    let file = |main: &(String, String), backup: &(String, String)| {
        keys_file(main.clone(), backup.clone())
    };
    let parse = |text: &str| Keys::parse(text).map(|keys| keys.as_slice().len());
    let good = file(&a, &b);
    assert_eq!(parse(&good), Ok(2));
    assert_eq!(parse(&file(&none(), &none())), Ok(0));
    // Druhý kľúč smie byť spoločný, prvý nie.
    assert_eq!(parse(&file(&a, &(b.0.clone(), a.1.clone()))), Ok(2));
    assert!(parse(&file(&a, &(a.0.clone(), b.1.clone()))).is_err());
    let lines: Vec<&str> = good.lines().skip(1).collect();
    let without = |skipped: usize| {
        let lines = lines.iter().enumerate();
        let kept = lines.filter(|(index, _)| *index != skipped);
        kept.map(|(_, line)| format!("{line}\n"))
            .collect::<String>()
    };
    let test_key = (
        SKUSOBNE_KLUCE.p384.to_owned(),
        SKUSOBNE_KLUCE.slhdsa.to_owned(),
    );
    for bad in [
        String::new(),
        file(&a, &none()),
        file(&none(), &b),
        file(&(a.0.clone(), String::new()), &b),
        file(&(String::new(), a.1.clone()), &b),
        file(&a, &(b.0[2..].to_owned(), b.1.clone())),
        file(&a, &(format!("02{}", &b.0[2..]), b.1.clone())),
        file(&a, &(b.0.to_uppercase(), b.1.clone())),
        file(&a, &(b.0.clone(), b.1[1..].to_owned())),
        file(&a, &(b.0.clone(), b.1.to_uppercase())),
        file(&a, &test_key),
        file(&a, &(b.0.clone(), test_key.1.clone())),
        file(&(test_key.0.clone(), a.1.clone()), &b),
        good.replace("zalozny-p384", "druhy-p384"),
        good.clone() + "treti-p384: \n",
        without(0),
        without(1),
        without(2),
        without(3),
        format!("{}\n{}\n{}\n{}\n", lines[2], lines[3], lines[0], lines[1]),
        // starý tvar s jediným kľúčom
        format!(
            "hlavny: {}\nzalozny: {}\n",
            "a1".repeat(64),
            "b2".repeat(64)
        ),
    ] {
        assert!(parse(&bad).is_err(), "{bad}");
    }
}

#[test]
fn misspelled_key_is_found_and_fingerprint_covers_both_keys() {
    let keys = trusted();
    let pair = keys.as_slice()[0].clone();
    assert_eq!(pair.check(), Ok(()));
    let change = |key: &str| {
        let last = if key.ends_with('0') { "1" } else { "0" };
        format!("{}{last}", &key[..key.len() - 1])
    };
    let mut first = pair.clone();
    first.p384 = change(&first.p384);
    assert!(first.check().is_err());
    let mut second = pair.clone();
    second.slhdsa = change(&second.slhdsa);
    assert_ne!(first.fingerprint(), pair.fingerprint());
    assert_ne!(second.fingerprint(), pair.fingerprint());
    let text = format!("{}\n{}", pair.p384, pair.slhdsa);
    assert_eq!(pair.fingerprint().0, digest(text.as_bytes()));
}
