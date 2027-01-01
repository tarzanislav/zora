//! Skúšky celej kontroly na dočasných repozitároch.

use super::*;
use std::path::PathBuf;

/// Dočasný repozitár, ktorý sa po skúške zmaže.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-privacy-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let repo = Self(path);
        repo.git(&["init", "--quiet"]);
        repo
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn commit(&self, message: &str, email: &str) {
        self.git(&["add", "--all"]);
        let email = format!("user.email={email}");
        self.git(&[
            "-c",
            "user.name=Skúška",
            "-c",
            &email,
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            message,
        ]);
    }

    fn git(&self, args: &[&str]) {
        super::git(&self.0, args).unwrap();
    }

    fn findings(&self, words: &Words) -> Vec<Finding> {
        check_with(&self.0, words).unwrap().findings
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn address() -> String {
    ["10.", "1.2.3"].concat()
}

#[test]
fn clean_repository_passes() {
    let repo = Repo::new("cisty");
    repo.write("README.md", "Vzor: \\\\server\\adresar, 192.0.2.1\n");
    repo.write("app/icons/icon.png", [0x89, b'P', 0xff, 0x00]);
    assert_eq!(repo.findings(&Words::default()), []);
    repo.commit("Prvý commit", "noreply@example.com");
    assert_eq!(repo.findings(&Words::default()), []);
}

#[test]
fn tracked_new_and_ignored_files() {
    let repo = Repo::new("subory");
    repo.write(".gitignore", "tajne/\n");
    repo.write("sledovany.txt", format!("prvý\nserver {}\n", address()));
    repo.commit("Pridané", "noreply@example.com");
    repo.write("novy.txt", address());
    repo.write("tajne/mimo.txt", address());
    let places: Vec<_> = repo
        .findings(&Words::default())
        .into_iter()
        .map(|f| (f.file.unwrap(), f.line.unwrap(), f.column.unwrap()))
        .collect();
    assert_eq!(
        places,
        [
            ("novy.txt".to_owned(), 1, 1),
            ("sledovany.txt".to_owned(), 2, 8)
        ]
    );
}

#[test]
fn forbidden_and_unreadable_files() {
    let repo = Repo::new("zakazane");
    repo.write("Zora.json", "{}");
    repo.write("okno.png", [0xff, 0xd8]);
    // súbor .reg z Windows býva v UTF-16
    repo.write("export.reg", [0xff, 0xfe, b'a', 0]);
    let files: Vec<_> = repo
        .findings(&Words::default())
        .into_iter()
        .map(|f| f.file.unwrap())
        .collect();
    // obrázok sa hlási dvakrát: za umiestnenie aj za obsah, ktorý sa nedá skontrolovať
    assert_eq!(files, ["Zora.json", "export.reg", "okno.png", "okno.png"]);
}

#[test]
fn commit_messages_and_authors_are_checked() {
    let repo = Repo::new("commity");
    repo.commit(
        &format!("Nadpis\n\nNa {} to ide", address()),
        "noreply@example.com",
    );
    repo.commit("V poriadku", &["clovek", "@", "vymyslene.sk"].concat());
    let messages: Vec<_> = repo
        .findings(&Words::default())
        .into_iter()
        .map(|f| f.message)
        .collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[0].contains("autor") && messages[1].contains("odosielateľ"));
    assert!(messages[2].contains("riadok správy 3"));
}

#[test]
fn narrowing_words_are_found_in_files_names_and_messages() {
    let word = ["uce", "bňa"].concat();
    let repo = Repo::new("zuzenie");
    repo.write("text.md", format!("prvý\nPre {word} č. 2\n"));
    repo.write(&format!("{word}.md"), "nič\n");
    repo.commit(&format!("Nadpis\n\n{word}"), "noreply@example.com");
    let findings = repo.findings(&Words::default());
    assert_eq!(findings.len(), 3, "{findings:?}");
    assert!(findings.iter().all(|f| f.message.contains("zužuj")));
}

#[test]
fn private_words_are_found_but_never_shown() {
    let repo = Repo::new("slova");
    let list = std::env::temp_dir().join(format!("zora-slova-{}.txt", std::process::id()));
    fs::write(&list, "žltohrad\n").unwrap();
    let words = Words::read(&list).unwrap();
    fs::remove_file(&list).unwrap();
    repo.write("Zltohrad.md", "nič\nmesto Žltohrad\n");
    repo.commit("Pre Žltohrad", "noreply@example.com");
    let findings = repo.findings(&words);
    assert_eq!(findings.len(), 3, "{findings:?}");
    let shown = format!("{findings:?}").to_lowercase();
    assert!(!shown.contains("ltohrad"), "{shown}");
}

#[test]
fn found_value_is_never_shown() {
    let repo = Repo::new("hodnota");
    repo.write("a.txt", address());
    let shown = format!("{:?}", repo.findings(&Words::default()));
    assert!(!shown.contains(&address()));
}

#[test]
fn version_like_an_address_passes_only_where_it_belongs() {
    let version = ["8.", "9.9.1"].concat();
    let other = ["8.", "9.7.1"].concat();
    let list = |host: &str, path: &str, name: &str, description: &str| {
        format!(
            r#"{{ "format": 1, "number": 1, "programs": [ {{
"id": "program.vzor", "name": "Vzor", "publisher": "Kto", "license": "MIT",
"website": "https://www.example.com/", "description": "{description}", "side_effect": "Nič.",
"section": "Nástroje", "version": "{version}", "verified": "2026-12-23",
"url": "https://{host}/{path}",
"size": 5, "disk": 5, "sha256": "{}", "kind": "nullsoft", "parameters": "/S /D={{target}}",
"uninstall": "/S", "folder": "Vzor",
"installed": {{ "key": null, "name": "{name}" }},
"updates_itself": false, "minutes": 5, "signer": null }} ] }}"#,
            "0".repeat(64)
        )
    };
    let found = |file: &str, text: &str| {
        let repo = Repo::new("cisla-verzii");
        repo.write(file, text);
        let findings = repo.findings(&Words::default());
        findings.iter().map(|f| f.line).collect::<Vec<_>>()
    };
    let programs = "catalog/programy.json";
    let host = "download.example.com";
    let path = format!("v{version}/a.{version}.exe?b_{version}_2");
    let name = format!("Vzor {version}+2");
    let good = list(host, &path, &name, "Na skúšku.");
    zora_core::programs::load(programs, &good).unwrap();
    assert_eq!(found(programs, &good), []);
    // To isté číslo ako server, v popise, v inom súbore alebo v zozname s chybou je adresa.
    let (url, installed, about) = (Some(5), Some(8), Some(3));
    for (file, text, line) in [
        (programs, list(&version, "a", "Vzor", "Nič."), url),
        (programs, list(host, "a", "Vzor", &version), about),
        ("catalog/pocitac.json", good.clone(), installed),
        (programs, good.replace("\"MIT\"", "\"\""), installed),
    ] {
        assert!(found(file, &text).contains(&line), "{text}");
    }
    // Iné číslo a súkromná adresa neprejdú ani na správnom mieste.
    for wrong in [&other, &address()] {
        let path = format!("a.{wrong}.exe");
        assert_eq!(found(programs, &list(host, &path, "Vzor", "Nič.")), [url]);
        let name = format!("Vzor {wrong}");
        assert_eq!(
            found(programs, &list(host, "a", &name, "Nič.")),
            [installed]
        );
    }
    let private = good.replace(&version, &address());
    assert!(found(programs, &private).contains(&url), "{private}");
}

#[test]
fn chapter_of_a_standard_passes_only_in_the_citing_files() {
    let found = |file: &str, text: &str| {
        let repo = Repo::new("cisla-kapitol");
        repo.write(file, text);
        repo.findings(&Words::default()).len()
    };
    let citing = "crates/zora-sign/src/p384.rs";
    let chapter = ["3.2", ".2.1"].concat();
    let good = format!("//! bod podľa SP 800-186, {chapter}; a {chapter}.\n");
    assert_eq!(found(citing, &good), 0);
    assert_eq!(found("crates/zora-sign/src/lib.rs", &good), 2);
    for wrong in [&address(), &format!("1{chapter}"), &format!("{chapter}9")] {
        assert_eq!(found(citing, &good.replacen(&chapter, wrong, 1)), 1);
    }
}
