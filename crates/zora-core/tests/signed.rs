//! Podpísaný zoznam: čo sa prijme a čo nie. Podpis je tu napodobnený, skutočný skúša `zora-win`.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read};

use serde::Deserialize;
use zora_core::programs::Day;
use zora_core::release::{Architecture, Release, Version, newer};
use zora_core::signed::{
    Content, Crypto, Digest, Keys, MAX_LIST, MAX_SIGNATURES, PublicKey, Refusal, Signature, open,
};
use zora_core::system::SystemError;

/// Napodobnený výpočet. Odtlačok závisí od každého bajtu a podpis vie vytvoriť, kto pozná kľúč.
struct Toy;

fn mix(data: &[u8]) -> [u8; 32] {
    let mut state = [0x9e37_79b9_7f4a_7c15_u64, 1, 2, 3];
    for (index, byte) in data.iter().enumerate() {
        let lane = index % 4;
        state[lane] = (state[lane] ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        state[(lane + 1) % 4] ^= state[lane].rotate_left(29);
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (state[index / 8] >> (8 * (index % 8))) as u8;
    }
    bytes
}

impl Crypto for Toy {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let mut bytes = Vec::new();
        data.read_to_end(&mut bytes)
            .map_err(|error| SystemError::Other(error.to_string()))?;
        Ok((bytes.len() as u64, Digest(mix(&bytes))))
    }

    fn verify(
        &self,
        key: &PublicKey,
        message: &Digest,
        signature: &Signature,
    ) -> Result<bool, SystemError> {
        Ok(toy_signature(key, message) == *signature)
    }
}

fn toy_signature(key: &PublicKey, message: &Digest) -> Signature {
    let half = mix(&[key.0.as_slice(), &message.0].concat());
    Signature([half, mix(&half)].concat().try_into().unwrap())
}

/// Nový kľúč pri každej skúške.
fn new_key() -> PublicKey {
    let random = RandomState::new();
    let numbers: Vec<u8> = (0..8)
        .flat_map(|n| random.hash_one(n).to_le_bytes())
        .collect();
    PublicKey(numbers.try_into().unwrap())
}

fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Riadok, ktorým `key` podpíše zoznam.
fn line(key: &PublicKey, list: &[u8]) -> String {
    let signature = toy_signature(key, &Digest(mix(list)));
    format!("{} {}\n", text(&mix(&key.0)), text(&signature.0))
}

struct Pair {
    main: PublicKey,
    backup: PublicKey,
    trusted: Keys,
}

fn pair() -> Pair {
    let (main, backup) = (new_key(), new_key());
    let file = format!(
        "# pre ľudí\nhlavny: {}\nzalozny: {}\n",
        text(&main.0),
        text(&backup.0)
    );
    let trusted = Keys::parse(&file).unwrap();
    assert_eq!(trusted.as_slice(), [main, backup]);
    Pair {
        main,
        backup,
        trusted,
    }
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
        text(&mix(PROGRAM))
    )
}

const RUNNING: Version = Version([0, 1, 9]);

/// Prijatie zoznamu tak, ako ho urobí ZORA 0.1.9, ktorá ešte žiadny nevidela.
fn accept(keys: &Keys, list: &[u8], signatures: &[u8]) -> Result<Release, Refusal> {
    newer(&Toy, keys, list, signatures, RUNNING, None)
}

/// Prijatie zmeneného zoznamu, ktorý je riadne podpísaný.
#[track_caller]
fn signed(from: &str, to: &str) -> Result<Release, Refusal> {
    let keys = pair();
    let list = list();
    assert!(list.contains(from), "v zozname chýba {from}");
    let list = list.replacen(from, to, 1);
    let signatures = line(&keys.main, list.as_bytes());
    accept(&keys.trusted, list.as_bytes(), signatures.as_bytes())
}

#[test]
fn either_key_is_enough() {
    let keys = pair();
    let list = list();
    let (main, backup) = (
        line(&keys.main, list.as_bytes()),
        line(&keys.backup, list.as_bytes()),
    );
    // Nová verzia môže priniesť kľúč, ktorý táto ešte nepozná.
    let unknown = line(&new_key(), list.as_bytes());
    for signatures in [
        main.clone(),
        backup.clone(),
        format!("{main}{backup}"),
        format!("{unknown}{backup}"),
        main.replace('\n', "\r\n"),
    ] {
        let release = accept(&keys.trusted, list.as_bytes(), signatures.as_bytes()).unwrap();
        assert_eq!(release.version, Version([0, 2, 0]));
        assert_eq!(release.date, Day(20810));
        assert_eq!(release.files[0].architecture, Architecture::X64);
        assert_eq!(release.files[0].check(&Toy, PROGRAM), Ok(()));
    }
}

#[test]
fn without_keys_nothing_is_valid() {
    let keys = pair();
    let unset = Keys::parse("hlavny:\nzalozny:\n").unwrap();
    assert!(unset.as_slice().is_empty());
    let list = list();
    let signatures = line(&keys.main, list.as_bytes());
    for signatures in [signatures.as_str(), ""] {
        let result = accept(&unset, list.as_bytes(), signatures.as_bytes());
        assert_eq!(result, Err(Refusal::NoKeys));
    }
}

#[test]
fn any_changed_missing_or_added_byte_breaks_the_signature() {
    let keys = pair();
    let list = list().into_bytes();
    let signatures = line(&keys.main, &list).into_bytes();
    let refused = |list: &[u8], signatures: &[u8]| {
        let result = accept(&keys.trusted, list, signatures);
        assert_eq!(result, Err(Refusal::BadSignature));
    };
    for index in 0..list.len() {
        let mut changed = list.clone();
        changed[index] ^= 1;
        refused(&changed, &signatures);
        refused(&list[..index], &signatures);
    }
    refused(&[&list, b" ".as_slice()].concat(), &signatures);
    // Posledný je koniec riadku, ten môže chýbať.
    for index in 0..signatures.len() - 1 {
        let mut changed = signatures.clone();
        changed[index] ^= 1;
        refused(&list, &changed);
        refused(&list, &signatures[..index]);
    }
    refused(&list, &signatures.to_ascii_uppercase());
    refused(&list, &[&signatures, b"\n".as_slice()].concat());
    // Značka kódovania, akú by pridal PowerShell alebo Poznámkový blok.
    refused(&list, &["\u{feff}".as_bytes(), &signatures].concat());
}

#[test]
fn foreign_key_is_refused_even_under_our_name() {
    let keys = pair();
    let list = list();
    let foreign = line(&new_key(), list.as_bytes());
    let (_, signature) = foreign.split_once(' ').unwrap();
    let ours = text(&mix(&keys.main.0));
    for signatures in [foreign.clone(), format!("{ours} {signature}")] {
        let result = accept(&keys.trusted, list.as_bytes(), signatures.as_bytes());
        assert_eq!(result, Err(Refusal::BadSignature));
    }
}

#[test]
fn too_long_is_refused_before_anything_else() {
    let keys = pair();
    for (size, expected) in [(MAX_LIST, Ok(())), (MAX_LIST + 1, Err(Refusal::TooLong))] {
        let mut list = list();
        list.push_str(&" ".repeat(size - list.len()));
        let signatures = line(&keys.main, list.as_bytes());
        let result = accept(&keys.trusted, list.as_bytes(), signatures.as_bytes());
        assert_eq!(result.map(|_| ()), expected);
    }
    let list = list();
    let signatures = line(&keys.main, list.as_bytes()).repeat(MAX_SIGNATURES / 194 + 1);
    let result = accept(&keys.trusted, list.as_bytes(), signatures.as_bytes());
    assert_eq!(result, Err(Refusal::TooLong));
}

#[test]
fn content_is_not_read_before_the_signature() {
    let keys = pair();
    let other = line(&keys.main, b"nieco ine");
    for list in ["", "{", r#"{"format": 9}"#, "\u{feff}{}"] {
        let result = accept(&keys.trusted, list.as_bytes(), other.as_bytes());
        assert_eq!(result, Err(Refusal::BadSignature), "{list}");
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
    let keys = pair();
    let list = list();
    let signatures = line(&keys.main, list.as_bytes());
    for (seen, expected) in [
        ([0, 1, 9], Ok(())),
        ([0, 2, 0], Ok(())),
        ([0, 2, 1], Err(Refusal::OlderList)),
        ([0, 10, 0], Err(Refusal::OlderList)),
    ] {
        let seen = Some(Version(seen));
        let (list, signatures) = (list.as_bytes(), signatures.as_bytes());
        let result = newer(&Toy, &keys.trusted, list, signatures, RUNNING, seen);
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
            file.check(&Toy, changed.as_slice()),
            Err(Refusal::DifferentFile)
        );
        assert_eq!(
            file.check(&Toy, &PROGRAM[..index]),
            Err(Refusal::DifferentFile)
        );
    }
    // Nekonečný súbor sa číta iba po hranicu.
    let endless = PROGRAM.chain(io::repeat(0));
    assert_eq!(file.check(&Toy, endless), Err(Refusal::DifferentFile));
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

    fn check(&self) -> Result<(), &'static str> {
        Ok(())
    }
}

#[test]
fn another_kind_of_list_uses_the_same_path() {
    let keys = pair();
    let list = format!(
        r#"{{ "format": 1, "druh": "zora-programy", "poradie": 3, "plati_do": "2027-03-31",
        "programy": {{ "priklad": "{}" }} }}"#,
        "a".repeat(64)
    );
    let signatures = line(&keys.backup, list.as_bytes());
    let (list, signatures) = (list.as_bytes(), signatures.as_bytes());
    let programs: Programs = open(&Toy, &keys.trusted, list, signatures).unwrap();
    assert_eq!(programs.plati_do, Day(20908));
    assert_eq!(
        accept(&keys.trusted, list, signatures),
        Err(Refusal::WrongKind)
    );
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
fn keys_are_both_or_none() {
    let (a, b) = ("a1".repeat(64), "b2".repeat(64));
    let file = |main: &str, backup: &str| format!("# x\n\nhlavny: {main}\nzalozny: {backup}\n");
    let parse = |text: &str| Keys::parse(text).map(|keys| keys.as_slice().len());
    assert_eq!(parse(&file(&a, &b)), Ok(2));
    assert_eq!(parse(&file("", "")), Ok(0));
    for bad in [
        String::new(),
        file(&a, ""),
        file("", &b),
        file(&a, &a),
        file(&a, &b[1..]),
        file(&a, &b.to_uppercase()),
        file(&a, &b).replace("zalozny", "druhy"),
        file(&a, &b) + "treti: \n",
        format!("zalozny: {b}\nhlavny: {a}\n"),
        format!("hlavny: {a}\n"),
    ] {
        assert!(parse(&bad).is_err(), "{bad}");
    }
}
