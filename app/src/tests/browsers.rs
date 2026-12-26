//! Odkazy a domovská stránka od profilu po záznam: adresy ani názvy odkazov z okna neodídu.

use zora_core::browsers::Browser;
use zora_core::catalog::{Hive, RegistryData};

use super::*;
use crate::view::preview;

const PROFILE: &str = r#"{"format":1,"volby":[
    {"id":"pocitac.odkazy","odkazy":{"priecinok":"Tajný priečinok","zoznam":[
        {"nazov":"Tajný odkaz","adresa":"https://tajne.example.com/a"}]}},
    {"id":"pocitac.domovska-stranka","text":"https://tajne.example.org"}]}"#;

fn policy(key: &str, value: &str) -> Place {
    Place::Registry {
        hive: Hive::LocalMachine,
        key: format!(r"SOFTWARE\Policies\{key}"),
        value: value.to_owned(),
    }
}

fn text(text: &str) -> State {
    State::Registry(Some(RegistryData::String(text.to_owned())))
}

fn is_private(text: &str) {
    let text = text.to_lowercase();
    for secret in ["tajn", "example", "cudzie"] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
}

#[test]
fn addresses_and_names_never_leave_the_window() {
    let bench = Bench::new("prehliadace");
    let (chrome, homepage) = (
        policy(r"Google\Chrome", "ManagedBookmarks"),
        policy(r"Mozilla\Firefox\Homepage", "URL"),
    );
    let foreign =
        text(r#"[{"toplevel_name":"Cudzie"},{"name":"Cudzie","url":"https://example.net"}]"#);
    bench.computer.put(chrome.clone(), foreign.clone());
    let file = Place::InitialPreferences(Browser::Chrome);
    bench.computer.put(file.clone(), State::File(None));
    bench.profile("Zora", PROFILE);

    let (_, shown) = bench.unattended(bench.session(), &["--iba-ukaz", "Zora"], false);
    let (code, log) = bench.unattended(bench.session(), &["--bez-otazok", "Zora"], false);
    assert_eq!(code, 0, "{log}");
    for part in [
        "odkazy v Edge: žiadne → 1 odkaz",
        "domovská stránka vo Firefoxe: nenastavená → vlastná adresa",
        "časť sa vynechala: odkazy v Chrome: už to určil niekto iný",
    ] {
        assert!(log.contains(part), "chýba „{part}“: {log}");
    }
    [&shown, &log].into_iter().for_each(|text| is_private(text));
    let Some(State::File(Some(made))) = bench.computer.get(&file) else {
        panic!("súbor pre Chrome nevznikol");
    };
    assert!(made.contains("https://tajne.example.org"));

    let (host, words) = (bench.host(), bench.words());
    let findings = host
        .words
        .catalog
        .iter()
        .map(|setting| preview(setting, words));
    is_private(&bench.report(&bench.session(), Ok(findings.collect()), ""));

    // Medzitým si stránku zmenil niekto iný; ani jeho adresa do záznamu nepatrí.
    bench
        .computer
        .put(homepage.clone(), text("https://cudzie.example"));
    let undone = bench.undo(bench.session());
    let kept = undone
        .rows
        .iter()
        .find(|row| row.id == "pocitac.domovska-stranka");
    assert!(
        kept.unwrap().notes[0].contains("medzitým"),
        "{:?}",
        undone.rows
    );
    is_private(&fs::read_to_string(undone.file.unwrap()).unwrap());
    assert_eq!(bench.computer.get(&chrome), Some(foreign));
    assert_eq!(bench.computer.get(&file), Some(State::File(None)));
}

/// Cudzí profil nemá odkazy podstrčiť potichu.
#[test]
fn window_points_out_links_from_a_profile() {
    let bench = Bench::new("prehliadace-profil");
    bench.profile("Zora", PROFILE);
    let host = bench.host();
    let opened = crate::profiles::load(
        &host,
        crate::profiles::Shelf::Program,
        "Zora",
        &bench.catalog,
    );
    let opened = format!("{:?}", opened.unwrap());
    assert!(opened.contains("odkazy alebo domovskú stránku"), "{opened}");
}

/// Aj z rozpísaného zoznamu, ktorý je ešte zlý, sa v chybe nahradí každá časť.
#[test]
fn typed_links_are_hidden_from_the_diary_one_by_one() {
    let text = r#"{"priecinok":"Môj","zoznam":[{"nazov":"Názov","adresa":"zlá adresa"}]}"#;
    let choice = Choice {
        id: "pocitac.odkazy".to_owned(),
        text: Some(text.to_owned()),
    };
    let typed = crate::typed(&[choice], None);
    assert_eq!(typed, ["Môj", "Názov", "zlá adresa", text]);
}
