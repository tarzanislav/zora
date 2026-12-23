//! Kontroly vydania: či sa smie zostaviť, či je v programe to, čo má byť, a či k nemu patrí
//! podpísaný zoznam.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::Path;

use zora_core::catalog::embedded;
use zora_core::record::Record;
use zora_core::release::{LIST, Release, SIGNATURES, Version};
use zora_core::signed::{Crypto, Digest, Keys, Signature, open};
use zora_core::stamp::Stamp;

use crate::Outcome;
use crate::report::{Finding, notice};

const KEYS: &str = "nastroje/verejne-kluce.txt";
const CHANGES: &str = "docs/zmeny.md";
const SAMPLES: &str = "crates/zora-core/tests/vzorky";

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
    let crypto = crypto()?;
    let nothing = (Digest([0; 32]), Signature([0; 64]));
    for (name, key) in ["hlavný", "záložný"].iter().zip(keys.as_slice()) {
        // Preklep v kľúči by sa inak ukázal, až keď ho bude treba.
        if let Err(error) = crypto.verify(key, &nothing.0, &nothing.1) {
            findings.push(Finding::in_file(KEYS, format!("{name} kľúč: {error}")));
        }
        let (_, fingerprint) = crypto
            .sha256(&mut key.0.as_slice())
            .map_err(|error| error.to_string())?;
        notice(&format!("release: {name} kľúč má odtlačok {fingerprint}"));
    }
    Ok(Outcome {
        findings,
        summary: format!("verzia {VERSION}, značka {tag}"),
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

/// Pečiatka v programe: verzia projektu, kľúče z repozitára a commit, z ktorého sa zostavovalo.
pub fn program(root: &Path, path: &Path) -> Result<Outcome, String> {
    let bytes = fs::read(path).map_err(|error| format!("súbor sa nedá prečítať: {error}"))?;
    let stamp = Stamp::find(&bytes)?;
    let commit = std::env::var("ZORA_COMMIT").unwrap_or_default();
    let findings = stamp_problems(&stamp, &read(root, KEYS)?, &commit);
    Ok(Outcome {
        findings: findings.into_iter().map(Finding::general).collect(),
        summary: format!(
            "verzia {}, commit {}",
            stamp.version,
            or_none(&stamp.commit)
        ),
    })
}

fn or_none(commit: &str) -> &str {
    if commit.is_empty() {
        "neuvedený"
    } else {
        commit
    }
}

fn stamp_problems(stamp: &Stamp, keys: &str, commit: &str) -> Vec<String> {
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
    if stamp.commit != commit {
        let (built, wanted) = (or_none(&stamp.commit), or_none(commit));
        problems.push(format!("Zora.exe je z commitu {built}, čakám {wanted}"));
    }
    problems
}

/// Podpísaný priečinok tým istým kódom, ktorým ho overí ZORA.
pub fn signed(root: &Path, folder: &Path) -> Result<Outcome, String> {
    let keys = Keys::parse(&read(root, KEYS)?)?;
    check_signed(folder, &keys, &*crypto()?)
}

fn check_signed(folder: &Path, keys: &Keys, crypto: &dyn Crypto) -> Result<Outcome, String> {
    let bytes = |name| fs::read(folder.join(name)).map_err(|error| format!("{name}: {error}"));
    let release: Release = open(crypto, keys, &bytes(LIST)?, &bytes(SIGNATURES)?)
        .map_err(|refusal| format!("{LIST}: {refusal}"))?;
    let mut findings = Vec::new();
    for file in &release.files {
        let program = bytes(&file.name)?;
        if let Err(refusal) = file.check(crypto, program.as_slice()) {
            findings.push(Finding::general(format!("{}: {refusal}", file.name)));
        }
        let version: Version = Stamp::find(&program)?.version;
        if version != release.version {
            let message = format!("{} má verziu {version}, v zozname je iná", file.name);
            findings.push(Finding::general(message));
        }
    }
    Ok(Outcome {
        findings,
        summary: format!("podpísaná verzia {} z {}", release.version, release.date),
    })
}

fn read(root: &Path, file: &str) -> Result<String, String> {
    fs::read_to_string(root.join(file)).map_err(|error| format!("{file}: {error}"))
}

#[cfg(windows)]
fn crypto() -> Result<Box<dyn Crypto>, String> {
    Ok(Box::new(zora_win::signature::Cng))
}

#[cfg(not(windows))]
fn crypto() -> Result<Box<dyn Crypto>, String> {
    Err("podpis a kľúče vie overiť iba Windows".to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use zora_core::signed::PublicKey;
    use zora_core::system::SystemError;

    use super::*;

    fn keys() -> String {
        format!(
            "hlavny: {}\nzalozny: {}\n",
            "a".repeat(128),
            "b".repeat(128)
        )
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

        let unset = "hlavny:\nzalozny:\n";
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
        let stamp = Stamp {
            version: VERSION.to_owned().try_into().unwrap(),
            commit: "abc".to_owned(),
            keys: keys(),
        };
        assert_eq!(stamp_problems(&stamp, &keys(), "abc"), [""; 0]);
        assert_eq!(stamp_problems(&stamp, &keys(), "").len(), 1);
        assert_eq!(
            stamp_problems(&stamp, &keys().replacen('a', "c", 1), "abc").len(),
            1
        );
        let other = Stamp {
            version: Version([9, 9, 9]),
            ..stamp
        };
        assert_eq!(stamp_problems(&other, &keys(), "abc").len(), 1);
    }

    /// Každý podpis platí a odtlačok je prvý bajt. Skutočný výpočet skúša `zora-win`.
    struct Agreeable;

    impl Crypto for Agreeable {
        fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
            let mut bytes = Vec::new();
            data.read_to_end(&mut bytes).unwrap();
            Ok((bytes.len() as u64, Digest([bytes[0]; 32])))
        }

        fn verify(&self, _: &PublicKey, _: &Digest, _: &Signature) -> Result<bool, SystemError> {
            Ok(true)
        }
    }

    #[test]
    fn signed_folder_must_hold_the_listed_program() {
        let folder = std::env::temp_dir().join(format!("zora-vydanie-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = format!(
            "MZ ZORA-PECIATKA\nverzia: {VERSION}\ncommit: \n{}ZORA-PECIATKA-KONIEC\n",
            keys()
        );
        let list = |version: &str, size: usize| {
            format!(
                r#"{{ "format": 1, "druh": "zora-vydanie", "poradie": 1, "vydane": "2027-01-01",
                "verzia": "{version}", "subory": [ {{ "nazov": "Zora.exe", "architektura": "x64",
                "velkost": {size}, "sha256": "{}" }} ] }}"#,
                "4d".repeat(32)
            )
        };
        // odtlačok kľúča zo samých „a“ je pri tomto výpočte bajt aa
        let line = format!("{} {}\n", "aa".repeat(32), "0".repeat(128));
        fs::write(folder.join("Zora.exe"), &program).unwrap();
        fs::write(folder.join(SIGNATURES), line).unwrap();
        let count = |list: String, keys: &str| {
            fs::write(folder.join(LIST), list).unwrap();
            let keys = Keys::parse(keys).unwrap();
            check_signed(&folder, &keys, &Agreeable).map(|outcome| outcome.findings.len())
        };
        assert_eq!(count(list(VERSION, program.len()), &keys()), Ok(0));
        assert_eq!(count(list(VERSION, 1), &keys()), Ok(1));
        assert_eq!(count(list("9.9.9", program.len()), &keys()), Ok(1));
        assert!(count(list(VERSION, program.len()), "hlavny:\nzalozny:\n").is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn samples_cover_a_known_version() {
        let samples = samples(&crate::repository_root()).unwrap();
        assert!(samples["0.0.1"].contains("pocitac.casove-pasmo"));
    }
}
