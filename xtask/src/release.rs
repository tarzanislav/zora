//! Kontroly vydania: či sa smie zostaviť, či je v programe to, čo má byť, a či k nemu patrí
//! podpísaný zoznam.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use zora_core::catalog::embedded;
use zora_core::record::Record;
use zora_core::release::{LIST, Release, SIGNATURE, SITE, Version};
use zora_core::signed::{Digest, Digests, Keys, open};
use zora_core::stamp::Stamp;
use zora_core::system::SystemError;
use zora_sign::{Odtlacok, sha2};

use crate::Outcome;
use crate::privacy::git;
use crate::report::{Finding, notice, warning};

const KEYS: &str = "nastroje/verejne-kluce.txt";
const CHANGES: &str = "docs/zmeny.md";
const SAMPLES: &str = "crates/zora-core/tests/vzorky";

/// Dvojice kľúčov v poradí, v akom sú v súbore.
const NAMES: [&str; 2] = ["hlavná", "záložná"];

/// Verzia z `Cargo.toml`, spoločná pre celý projekt.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Pred zostavením: či značka, kľúče, zoznam zmien aj vzorky záznamov patria k tejto verzii.
pub fn before_build(root: &Path, tag: &str) -> Result<Outcome, String> {
    let keys = Keys::parse(&read(root, KEYS)?)?;
    let settings = embedded().map_err(|_| "katalóg nie je správny".to_owned())?;
    let settings = settings.settings.into_iter().map(|setting| setting.id);
    let samples = samples(root)?;
    let mut findings = problems(
        tag,
        &keys,
        &read(root, CHANGES)?,
        samples.get(VERSION),
        &settings.collect(),
    );
    for (name, pair) in NAMES.iter().zip(keys.as_slice()) {
        // Preklep v kľúči by sa inak ukázal, až keď ho bude treba.
        if let Err(error) = pair.check() {
            findings.push(Finding::in_file(KEYS, format!("{name} dvojica: {error}")));
        }
        let fingerprint = pair.fingerprint();
        notice(&format!(
            "release: {name} dvojica kľúčov má odtlačok {fingerprint}"
        ));
    }
    if let Some(before) = previous(root, project_version()?)? {
        findings.extend(changed_keys(&before, &keys));
    }
    Ok(Outcome {
        findings,
        summary: format!("verzia {VERSION}, značka {tag}"),
    })
}

fn project_version() -> Result<Version, String> {
    Ok(VERSION.to_owned().try_into()?)
}

/// Predošlé vydanie: jeho verzia a kľúče, ktorým verí. `None` znamená, že ešte žiadne nebolo.
struct Previous {
    version: Version,
    keys: Keys,
}

/// Nájde ho podľa najvyššej značky pred verziou `now`.
fn previous(root: &Path, now: Version) -> Result<Option<Previous>, String> {
    let tags = git(root, &["tag", "--list", "v*"])?;
    let versions = tags
        .lines()
        .filter_map(|tag| Version::try_from(tag.strip_prefix('v')?.to_owned()).ok());
    let Some(version) = versions.filter(|version| *version < now).max() else {
        return Ok(None);
    };
    let keys = Keys::parse(&git(root, &["show", &format!("v{version}:{KEYS}")])?)?;
    Ok(Some(Previous { version, keys }))
}

/// Zmenu kľúčov ohlási. Bez jedinej spoločnej dvojice by nové vydanie neprijala žiadna staršia ZORA.
fn changed_keys(before: &Previous, keys: &Keys) -> Option<Finding> {
    let Previous { version, keys: old } = before;
    for (name, pair) in NAMES.iter().zip(old.as_slice()) {
        if !keys.as_slice().contains(pair) {
            warning(&format!(
                "release: {name} dvojica kľúčov zo ZORY {version} v tomto vydaní nie je. Ak si ju nemenil, \
                 niekto ti zmenil {KEYS}"
            ));
        }
    }
    let common = |pair| keys.as_slice().contains(pair);
    (!old.as_slice().iter().any(common)).then(|| {
        let message =
            format!("so ZOROU {version} nie je spoločná ani jedna dvojica kľúčov, neprijala by ho");
        Finding::in_file(KEYS, message)
    })
}

fn problems(
    tag: &str,
    keys: &Keys,
    changes: &str,
    samples: Option<&BTreeSet<String>>,
    settings: &BTreeSet<String>,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    if tag != format!("v{VERSION}") {
        let message = format!("značka {tag} nepatrí k verzii {VERSION}");
        findings.push(Finding::in_file("Cargo.toml", message));
    }
    if keys.as_slice().is_empty() {
        let message = "kľúče nie sú nastavené, vydanie sa nedá zostaviť";
        findings.push(Finding::in_file(KEYS, message.to_owned()));
    }
    let heading = format!("## {VERSION}");
    let is_heading = |line: &str| {
        line.strip_prefix(&heading)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    if !changes.lines().any(is_heading) {
        let message = format!("chýba časť „{heading}“");
        findings.push(Finding::in_file(CHANGES, message));
    }
    match samples {
        None => findings.push(Finding::in_file(
            SAMPLES,
            format!("chýbajú vzorky záznamov verzie {VERSION}"),
        )),
        Some(samples) => findings.extend(settings.difference(samples).map(|id| {
            Finding::in_file(SAMPLES, format!("vo vzorkách {VERSION} chýba voľba {id}"))
        })),
    }
    findings
}

/// Označenia volieb v záznamoch každej verzie, z ktorej sú vzorky. Je to zároveň zoznam označení,
/// ktoré z katalógu nesmú zmiznúť.
pub fn samples(root: &Path) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let failed = |error| format!("{SAMPLES}: {error}");
    let mut versions = BTreeMap::new();
    for version in fs::read_dir(root.join(SAMPLES)).map_err(failed)? {
        let version = version.map_err(failed)?;
        let mut settings = BTreeSet::new();
        for file in fs::read_dir(version.path()).map_err(failed)? {
            let file = File::open(file.map_err(failed)?.path()).map_err(failed)?;
            let record = Record::read(file)?;
            settings.extend(record.entries.into_iter().map(|entry| entry.setting));
        }
        versions.insert(version.file_name().to_string_lossy().into_owned(), settings);
    }
    Ok(versions)
}

/// Pečiatka v programe: verzia projektu, kľúče z repozitára, commit a značka, z ktorých sa zostavovalo,
/// a jediná adresa, na ktorej smie hľadať nové vydania.
pub fn program(root: &Path, path: &Path) -> Result<Outcome, String> {
    let bytes = fs::read(path).map_err(|error| format!("súbor sa nedá prečítať: {error}"))?;
    let stamp = Stamp::find(&bytes)?;
    let built = |name| std::env::var(name).unwrap_or_default();
    let (commit, tag) = (built("ZORA_COMMIT"), built("ZORA_ZNACKA"));
    let findings = stamp_problems(&stamp, &read(root, KEYS)?, &commit, &tag);
    Ok(Outcome {
        findings: findings.into_iter().map(Finding::general).collect(),
        summary: format!(
            "verzia {}, commit {}, vydanie {}",
            stamp.version,
            or_none(&stamp.commit),
            or_none(&stamp.tag)
        ),
    })
}

fn or_none(text: &str) -> &str {
    if text.is_empty() { "neuvedené" } else { text }
}

fn stamp_problems(stamp: &Stamp, keys: &str, commit: &str, tag: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if stamp.version.to_string() != VERSION {
        problems.push(format!(
            "Zora.exe má verziu {}, projekt {VERSION}",
            stamp.version
        ));
    }
    if stamp.keys != keys {
        problems.push(format!("v Zora.exe sú iné verejné kľúče než v {KEYS}"));
    }
    for (what, built, wanted) in [
        ("commit", stamp.commit.as_str(), commit),
        ("značku vydania", &stamp.tag, tag),
        ("adresu vydaní", &stamp.site, SITE),
    ] {
        if built != wanted {
            let (built, wanted) = (or_none(built), or_none(wanted));
            problems.push(format!("Zora.exe má {what} {built}, čakám {wanted}"));
        }
    }
    problems
}

/// Podpísaný priečinok tým istým kódom, ktorým ho overí ZORA. Prijať ho musí aj predošlé vydanie
/// a program v ňom musí byť zo svojej značky.
pub fn signed(root: &Path, folder: &Path) -> Result<Outcome, String> {
    let keys = read(root, KEYS)?;
    let commit = git(root, &["rev-list", "-n", "1", &format!("v{VERSION}")])?;
    let previous = previous(root, project_version()?)?;
    check_signed(folder, &keys, commit.trim(), previous.as_ref())
}

fn check_signed(
    folder: &Path,
    keys: &str,
    commit: &str,
    previous: Option<&Previous>,
) -> Result<Outcome, String> {
    let bytes = |name| fs::read(folder.join(name)).map_err(|error| format!("{name}: {error}"));
    let (list, signature) = (bytes(LIST)?, bytes(SIGNATURE)?);
    let accept = |keys: &Keys| open::<Release>(keys, &list, &signature);
    let release = accept(&Keys::parse(keys)?).map_err(|refusal| format!("{LIST}: {refusal}"))?;
    let mut findings = Vec::new();
    if let Some(Previous { version, keys }) = previous
        && let Err(refusal) = accept(keys)
    {
        let message = format!("ZORA {version} by toto vydanie neprijala: {refusal}");
        findings.push(Finding::general(message));
    }
    for file in &release.files {
        let program = bytes(&file.name)?;
        if let Err(refusal) = file.check(&Plain, program.as_slice()) {
            findings.push(Finding::general(format!("{}: {refusal}", file.name)));
        }
        let stamp = Stamp::find(&program)?;
        let tag = format!("v{}", release.version);
        let problems = stamp_problems(&stamp, keys, commit, &tag);
        findings.extend(problems.into_iter().map(Finding::general));
    }
    Ok(Outcome {
        findings,
        summary: format!("podpísaná verzia {}", release.version),
    })
}

fn read(root: &Path, file: &str) -> Result<String, String> {
    fs::read_to_string(root.join(file)).map_err(|error| format!("{file}: {error}"))
}

/// Odtlačky počítané bez Windows, takže sa vydanie dá overiť na každom systéme.
struct Plain;

impl Digests for Plain {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let mut bytes = Vec::new();
        data.read_to_end(&mut bytes)
            .map_err(|error| SystemError::Other(error.to_string()))?;
        let mut digest = [0; 32];
        digest.copy_from_slice(&sha2::Sha256::z(&bytes));
        Ok((bytes.len() as u64, Digest(digest)))
    }
}

#[cfg(test)]
#[path = "../../crates/zora-core/tests/parts/signer.rs"]
#[allow(dead_code)]
mod signer;

#[cfg(test)]
mod tests {
    use super::signer::{Signer, digest, keys_file, text};
    use super::*;

    fn keys() -> String {
        pair('a', 'b')
    }

    fn found(tag: &str, keys: &str, changes: &str, samples: Option<&[&str]>) -> Vec<String> {
        let set = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        let keys = Keys::parse(keys).unwrap();
        let samples = samples.map(set);
        let problems = problems(tag, &keys, changes, samples.as_ref(), &set(&["a", "b"]));
        problems
            .into_iter()
            .filter_map(|finding| finding.file)
            .collect()
    }

    #[test]
    fn release_needs_everything_at_once() {
        let tag = format!("v{VERSION}");
        let changes = format!("# Zmeny\n\n## {VERSION} (1. 1. 2027)\n");
        let all: Option<&[&str]> = Some(&["a", "b", "stara"]);
        assert_eq!(found(&tag, &keys(), &changes, all), [""; 0]);

        let unset = &unset();
        assert_eq!(found(&tag, unset, &changes, all), [KEYS]);
        for tag in [VERSION, "v9.9.9", "", &format!("{tag}-beta")] {
            assert_eq!(found(tag, &keys(), &changes, all), ["Cargo.toml"]);
        }
        for changes in [
            "## Nevydané",
            &format!("## {VERSION}1"),
            &format!("### {VERSION}"),
        ] {
            assert_eq!(found(&tag, &keys(), changes, all), [CHANGES]);
        }
        assert_eq!(found(&tag, &keys(), &changes, None), [SAMPLES]);
        assert_eq!(found(&tag, &keys(), &changes, Some(&["a"])), [SAMPLES]);
    }

    #[test]
    fn stamp_must_match_the_repository() {
        let stamp = |tag: &str| Stamp {
            version: VERSION.to_owned().try_into().unwrap(),
            commit: "abc".to_owned(),
            tag: tag.to_owned(),
            site: SITE.to_owned(),
            keys: keys(),
        };
        let count = |stamp: &Stamp, keys: &str, commit: &str, tag: &str| {
            stamp_problems(stamp, keys, commit, tag).len()
        };
        let good = stamp("v1");
        assert_eq!(count(&good, &keys(), "abc", "v1"), 0);
        assert_eq!(count(&good, &keys(), "", "v1"), 1);
        assert_eq!(count(&good, &keys().replacen('a', "c", 1), "abc", "v1"), 1);
        // Vývojová zostava značku nemá a vydať sa nedá; a naopak, bez značky sa vydanie nezostaví.
        assert_eq!(count(&stamp(""), &keys(), "abc", "v1"), 1);
        assert_eq!(count(&good, &keys(), "abc", ""), 1);
        assert_eq!(count(&stamp(""), &keys(), "abc", ""), 0);
        let other = Stamp {
            version: Version([9, 9, 9]),
            ..stamp("v1")
        };
        assert_eq!(count(&other, &keys(), "abc", "v1"), 1);
        // Skúšobná zostava, ktorá hľadá vydania na tomto počítači.
        let other = Stamp {
            site: "https://localhost/zora/releases".to_owned(),
            ..stamp("v1")
        };
        assert_eq!(count(&other, &keys(), "abc", "v1"), 1);
    }

    /// Dvojice zo samých číslic `main` a `backup`. Podpísať sa nimi nedá.
    fn pair(main: char, backup: char) -> String {
        let key = |digit: char, length| digit.to_string().repeat(length);
        let pair = |digit| (format!("04{}", key(digit, 192)), key(digit, 64));
        keys_file(pair(main), pair(backup))
    }

    fn unset() -> String {
        keys_file(Default::default(), Default::default())
    }

    fn before(main: char, backup: char) -> Previous {
        Previous {
            version: Version([0, 0, 0]),
            keys: Keys::parse(&pair(main, backup)).unwrap(),
        }
    }

    #[test]
    fn one_pair_may_change_but_never_both() {
        let changed = |main, backup| {
            let keys = Keys::parse(&pair(main, backup)).unwrap();
            changed_keys(&before('a', 'b'), &keys).is_some()
        };
        assert!(!changed('a', 'b') && !changed('a', 'c') && !changed('c', 'b'));
        assert!(!changed('b', 'a') && !changed('b', 'c'));
        assert!(changed('c', 'd'));
    }

    #[test]
    fn previous_release_is_the_highest_lower_tag() {
        let root = std::env::temp_dir().join(format!("zora-znacky-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("nastroje")).unwrap();
        let run = |args: &[&str]| git(&root, args).unwrap();
        run(&["init", "--quiet"]);
        run(&["config", "user.name", "vzor"]);
        run(&["config", "user.email", "noreply@example.com"]);
        run(&["config", "commit.gpgsign", "false"]);
        let version = |text: &str| Version::try_from(text.to_owned()).unwrap();
        let found = |now: &str| previous(&root, version(now)).unwrap();
        assert!(found("9.9.9").is_none());
        // Poradie podľa písmen by za najvyššiu pokladalo 0.9.0.
        for (tag, main) in [
            ("v0.9.0", '1'),
            ("v0.10.0", '2'),
            ("v0.11.0", '3'),
            ("vzor", '4'),
        ] {
            fs::write(root.join(KEYS), pair(main, 'f')).unwrap();
            run(&["add", "."]);
            run(&["commit", "--quiet", "-m", tag]);
            run(&["tag", tag]);
        }
        let last = found("0.11.0").unwrap();
        assert_eq!(last.version, version("0.10.0"));
        assert_eq!(last.keys, Keys::parse(&pair('2', 'f')).unwrap());
        assert!(found("0.9.0").is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn signed_folder_must_hold_the_listed_program() {
        let folder = std::env::temp_dir().join(format!("zora-vydanie-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (main, backup) = (Signer::new(), Signer::new());
        let keys = || keys_file(main.public(), backup.public());
        let program = |tag: &str| {
            format!(
                "MZ ZORA-PECIATKA\nverzia: {VERSION}\ncommit: abc\nvydanie: {tag}\nadresa: {SITE}\n\
                 {}ZORA-PECIATKA-KONIEC\n",
                keys()
            )
        };
        let list = |version: &str, program: &str, size: usize| {
            format!(
                r#"{{ "format": 1, "druh": "zora-vydanie", "vydane": "2027-01-01",
                "verzia": "{version}", "subory": [ {{ "nazov": "Zora.exe", "architektura": "x64",
                "velkost": {size}, "sha256": "{}" }} ] }}"#,
                text(&digest(program.as_bytes()))
            )
        };
        let count = |program: &str, list: String, keys: &str, before: Option<&Previous>| {
            fs::write(folder.join(SIGNATURE), main.sign(list.as_bytes())).unwrap();
            fs::write(folder.join("Zora.exe"), program).unwrap();
            fs::write(folder.join(LIST), list).unwrap();
            check_signed(&folder, keys, "abc", before).map(|outcome| outcome.findings.len())
        };
        let before = |keys: String| Previous {
            version: Version([0, 0, 0]),
            keys: Keys::parse(&keys).unwrap(),
        };
        let good = program(&format!("v{VERSION}"));
        let right = || list(VERSION, &good, good.len());
        assert_eq!(count(&good, right(), &keys(), None), Ok(0));
        let shorter = list(VERSION, &good, good.len() - 1);
        assert_eq!(count(&good, shorter, &keys(), None), Ok(1));
        let other = list(VERSION, "MZ", good.len());
        assert_eq!(count(&good, other, &keys(), None), Ok(1));
        let version = list("9.9.9", &good, good.len());
        assert_eq!(count(&good, version, &keys(), None), Ok(1));
        assert!(count(&good, right(), &unset(), None).is_err());
        assert!(count(&good, right(), &pair('a', 'b'), None).is_err());
        // Predošlá ZORA ho musí prijať tiež: pozná dvojicu, ktorá podpísala, alebo nie.
        let stranger = Signer::new();
        let knows = before(keys_file(stranger.public(), main.public()));
        assert_eq!(count(&good, right(), &keys(), Some(&knows)), Ok(0));
        let (p384, _) = main.public();
        let half = (p384, stranger.public().1);
        for keys_before in [
            keys_file(stranger.public(), backup.public()),
            // Pozná z nej iba polovicu.
            keys_file(half, backup.public()),
        ] {
            let before = before(keys_before);
            assert_eq!(count(&good, right(), &keys(), Some(&before)), Ok(1));
        }
        // Vývojová zostava, hoci riadne podpísaná.
        let built = program("");
        let development = list(VERSION, &built, built.len());
        assert_eq!(count(&built, development, &keys(), None), Ok(1));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn samples_cover_a_known_version() {
        let samples = samples(&crate::repository_root()).unwrap();
        assert!(samples["0.0.1"].contains("pocitac.casove-pasmo"));
    }
}
