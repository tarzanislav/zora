//! Odkazy a domovská stránka: kam sa zapíšu, čo ostane cudzie a čo sa presne vráti.

use zora_core::apply::Outcome;
use zora_core::browsers::{Browser, Links, today};
use zora_core::catalog::{Hive, Operation, RegistryData, Setting};
use zora_core::describe::{Private, Words};
use zora_core::names::Named;
use zora_core::plan::{NotApplicable, Status, plan};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::state::{MAX_TEXT, Place, State};

use crate::memory::{Fault, Memory};
use crate::{find, outcome, places, real_catalog, undo};

const LINKS: &str = "pocitac.odkazy";
const HOMEPAGE: &str = "pocitac.domovska-stranka";

/// Príklad z katalógu tak, ako ho má dostať prehliadač.
const POLICY: &str =
    r#"[{"toplevel_name":"Moje odkazy"},{"name":"Example","url":"https://example.com/"}]"#;

const FILE: &str = r#"{
  "browser": {
    "show_home_button": true
  },
  "homepage": "https://www.google.sk",
  "homepage_is_newtabpage": false,
  "session": {
    "restore_on_startup": 4,
    "startup_urls": [
      "https://www.google.sk"
    ]
  }
}"#;

pub fn text(text: &str) -> State {
    State::Registry(Some(RegistryData::String(text.to_owned())))
}

fn file(text: &str) -> State {
    State::File(Some(text.to_owned()))
}

/// Či operácia zapisuje do prehliadača to, čo napísal človek.
pub fn is_own(operation: &Operation) -> bool {
    match operation {
        Operation::Text(field) => field.name.is_in_browsers(),
        Operation::Browser(_) => true,
        _ => false,
    }
}

/// Cieľ a prázdne miesto.
pub fn starts(operation: &Operation) -> Vec<State> {
    match operation.place() {
        Some(Place::InitialPreferences(_)) => vec![file(FILE), State::File(None)],
        Some(Place::Registry { value, .. }) if value == "URL" => {
            vec![text("https://www.google.sk"), State::Registry(None)]
        }
        _ => vec![text(POLICY), State::Registry(None)],
    }
}

fn policy(key: &str, value: &str) -> Place {
    Place::Registry {
        hive: Hive::LocalMachine,
        key: format!(r"SOFTWARE\Policies\{key}"),
        value: value.to_owned(),
    }
}

fn left_out(system: &Memory, setting: &Setting) -> (Status, Vec<String>) {
    let item = plan(system, [setting]).remove(0);
    (item.status, item.left_out)
}

fn chrome() -> Place {
    policy(r"Google\Chrome", "ManagedBookmarks")
}

#[test]
fn every_browser_gets_the_list_in_its_own_place() {
    let catalog = real_catalog();
    let links = find(&catalog, LINKS);
    assert_eq!(
        places(links),
        [
            chrome(),
            policy(r"Microsoft\Edge", "ManagedFavorites"),
            policy(r"Mozilla\Firefox", "ManagedBookmarks"),
            policy(r"Google\Chrome\Recommended", "BookmarkBarEnabled"),
            policy(r"Microsoft\Edge\Recommended", "FavoritesBarEnabled"),
            policy(r"Mozilla\Firefox", "DisplayBookmarksToolbar"),
        ]
    );
    let homepage = find(&catalog, HOMEPAGE);
    assert_eq!(
        places(homepage),
        [
            policy(r"Mozilla\Firefox\Homepage", "URL"),
            policy(r"Mozilla\Firefox\Homepage", "Locked"),
            policy(r"Mozilla\Firefox\Homepage", "StartPage"),
            Place::InitialPreferences(Browser::Chrome),
            Place::InitialPreferences(Browser::Edge),
        ]
    );
}

#[test]
fn browser_that_somebody_else_manages_is_left_alone() {
    let catalog = real_catalog();
    let links = find(&catalog, LINKS);
    let foreign = text(r#"[{"toplevel_name":"Cudzie"},{"name":"A","url":"https://example.org"}]"#);
    let mut system = Memory::new(vec![(chrome(), foreign.clone())]);
    let (status, reasons) = left_out(&system, links);
    let Status::Change(changes) = status else {
        panic!("{status:?}");
    };
    // Bez odkazov ani lišty v Chrome; dôvod je iba raz.
    let changed: Vec<Place> = changes.into_iter().map(|change| change.place).collect();
    let rest = places(links);
    assert_eq!(changed, [&rest[1..3], &rest[4..6]].concat());
    assert_eq!(
        reasons,
        ["odkazy v Chrome: už to určil niekto iný, ZORA to nechá tak"]
    );
    let (result, record) = outcome(&mut system, links);
    assert_eq!(result, Outcome::Changed);
    assert_eq!(system.get(&chrome()), Some(&foreign));
    undo(&mut system, &catalog, &record);
    assert_eq!(system.get(&chrome()), Some(&foreign));

    // Cudzia lišta neprekáža odkazom.
    let bar = policy(r"Mozilla\Firefox", "DisplayBookmarksToolbar");
    let system = Memory::new(vec![(bar, text("never"))]);
    let (status, reasons) = left_out(&system, links);
    assert!(matches!(status, Status::Change(changes) if changes.len() == 5));
    let expected = "lišta záložiek vo Firefoxe: už to určil niekto iný, ZORA to nechá tak";
    assert_eq!(reasons, [expected]);

    // Keď niekto určil všetko, voľba sa počítača netýka.
    let all = places(links).into_iter().take(3);
    let system = Memory::new(all.map(|place| (place, foreign.clone())).collect());
    let (status, _) = left_out(&system, links);
    let Status::NotApplicable(NotApplicable::Absent(reason)) = status else {
        panic!("{status:?}");
    };
    assert_eq!(reason.matches("niekto iný").count(), 3);
}

#[test]
fn foreign_links_are_replaced_only_when_asked_and_come_back() {
    let catalog = real_catalog();
    let links = find(&catalog, LINKS);
    let mut list = Links::parse(links.text().unwrap().1).unwrap();
    list.replace = true;
    let links = links.filled(list.to_text().as_deref()).unwrap();
    let foreign = text("nie je to ani JSON");
    let mut system = Memory::new(vec![(chrome(), foreign.clone())]);
    let (result, record) = outcome(&mut system, &links);
    assert_eq!(result, Outcome::Changed);
    assert_eq!(system.get(&chrome()), Some(&text(POLICY)));
    assert_eq!(record.entries[0].changes.len(), 6);
    let record = Record::from_json(&record.to_json().unwrap()).unwrap();
    let undone = undo(&mut system, &catalog, &record);
    assert!(undone.iter().all(|one| *one == RevertOutcome::Restored));
    assert_eq!(system.get(&chrome()), Some(&foreign));

    // Správca Firefoxu mohol použiť typ, ktorý by ZORA nevedela vrátiť. Ani na želanie ho neprepíše.
    let firefox = policy(r"Mozilla\Firefox", "ManagedBookmarks");
    let system = Memory::new(vec![]).with_fault(&firefox, Fault::StrangeType);
    let (status, reasons) = left_out(&system, &links);
    assert!(matches!(status, Status::Change(changes) if changes.len() == 4));
    assert!(reasons.len() == 1 && reasons[0].contains("odkazy vo Firefoxe: je tam údaj"));
}

/// Druhý beh s iným zoznamom nahradí iba to, čo podľa záznamov zapísala ZORA.
#[test]
fn own_links_can_be_changed_later() {
    let catalog = real_catalog();
    let links = find(&catalog, LINKS);
    let mut system = Memory::new(vec![]);
    let (_, first) = outcome(&mut system, links);
    let newer = r#"{"priecinok":"Nové","zoznam":[{"nazov":"B","adresa":"http://example.org"}]}"#;
    let newer = links.filled(Some(newer)).unwrap();
    // Bez záznamu by to mohli byť odkazy niekoho iného.
    let status = left_out(&system, &newer).0;
    assert!(matches!(status, Status::NotApplicable(_)));
    let own = first.entries[0].changes.iter();
    system.own = own
        .map(|change| (change.place.clone(), change.applied.clone()))
        .collect();
    let (result, second) = outcome(&mut system, &newer);
    assert_eq!(result, Outcome::Changed);
    assert_eq!(second.entries[0].changes.len(), 3);
    for record in [&second, &first] {
        undo(&mut system, &catalog, record);
    }
    assert_eq!(system.get(&chrome()), None);
}

#[test]
fn foreign_file_is_only_completed_and_comes_back_exactly() {
    let catalog = real_catalog();
    let homepage = find(&catalog, HOMEPAGE);
    let place = Place::InitialPreferences(Browser::Chrome);
    // Inštalátor Chrome necháva na začiatku súboru značku kódovania.
    let original =
        "\u{feff}{ \"distribution\" : {\"skip_first_run_ui\":true},\r\n \"browser\":{\"a\":1} }";
    let mut system = Memory::new(vec![(place.clone(), file(original))]);
    let (result, record) = outcome(&mut system, homepage);
    assert_eq!(result, Outcome::Changed);
    let Some(State::File(Some(made))) = system.get(&place).cloned() else {
        panic!("súbor zmizol");
    };
    assert!(made.starts_with('{'), "{made}");
    for part in [
        "skip_first_run_ui",
        "\"a\": 1",
        "show_home_button",
        "https://www.google.sk",
    ] {
        assert!(made.contains(part), "{part}: {made}");
    }
    undo(&mut system, &catalog, &record);
    assert_eq!(system.get(&place), Some(&file(original)));

    // Vlastná stránka niekoho iného, súbor, ktorý sa nedá čítať, a časť iného druhu ostávajú.
    for foreign in [
        r#"{"homepage":"https://example.org"}"#,
        r#"{"session":{"restore_on_startup":5}}"#,
        "",
        "[]",
        r#"{"browser":1}"#,
        &format!(r#"{{"a":"{}"}}"#, "x".repeat(MAX_TEXT)),
    ] {
        let system = Memory::new(vec![(place.clone(), file(foreign))]);
        let (status, reasons) = left_out(&system, homepage);
        assert!(matches!(status, Status::Change(changes) if changes.len() == 3));
        assert!(
            reasons[0].starts_with("domovská stránka v Chrome"),
            "{foreign}: {reasons:?}"
        );
    }
}

#[test]
fn missing_browser_is_left_out_with_a_reason() {
    let catalog = real_catalog();
    let homepage = find(&catalog, HOMEPAGE);
    let (status, reasons) = left_out(&Memory::new(vec![]), homepage);
    assert!(matches!(status, Status::Change(changes) if changes.len() == 3));
    assert_eq!(reasons.len(), 2);
}

/// Do záznamu ide iba počet odkazov a slovo o stránke, do okna aj názvy.
#[test]
fn addresses_and_names_stay_out_of_the_log() {
    let catalog = real_catalog();
    let mut system = Memory::new(vec![]);
    let words = |system: &Memory, setting: &Setting| {
        let words = Words {
            catalog: &catalog,
            system,
        };
        let item = plan(system, [setting]).remove(0);
        let Status::Change(changes) = item.status else {
            panic!("niet čo meniť");
        };
        let all = changes.iter();
        let all = all.flat_map(|c| words.differences(&c.place, &c.original, &c.applied));
        all.collect::<Vec<_>>()
    };
    let links = words(&system, find(&catalog, LINKS));
    let first = &links[0];
    assert_eq!(first.to_string(), "odkazy v Chrome: žiadne → 1 odkaz");
    let homepage = words(&system, find(&catalog, HOMEPAGE));
    assert_eq!(homepage[0].to, "https://www.google.sk");
    assert_eq!(
        homepage[0].private,
        Some(Private::Words("nenastavená", "vlastná adresa"))
    );

    assert_eq!(today(&system, Named::Links), None);
    let links = [chrome(), policy(r"Microsoft\Edge", "ManagedFavorites")];
    for place in &links {
        system.set(place, text(POLICY));
    }
    let nested = r#"[{"toplevel_name":"X"},{"name":"P","children":[{"name":"A","url":"u"},{"name":"B","url":"u"}]}]"#;
    let firefox = policy(r"Mozilla\Firefox", "ManagedBookmarks");
    system.set(&firefox, text(nested));
    assert_eq!(
        today(&system, Named::Links).unwrap(),
        "Chrome, Edge: priečinok „Moje odkazy“ – Example; Firefox: priečinok „X“ – A, B"
    );
    let words = Words {
        catalog: &catalog,
        system: &system,
    };
    let values = words.values(&firefox, &text(nested));
    assert_eq!(
        values,
        [("odkazy vo Firefoxe".to_owned(), "2 odkazy".to_owned())]
    );
    // Rovnaký počet, iný obsah.
    let changed = words.describe(&firefox, &text(nested), &text(&nested.replace('B', "C")));
    assert_eq!(changed, ["odkazy vo Firefoxe: 2 odkazy → 2 odkazy (iné)"]);
}

#[test]
fn blank_choice_changes_nothing_and_asks_nothing() {
    let catalog = zora_core::catalog::embedded().unwrap().settings;
    for id in [LINKS, HOMEPAGE] {
        let mut system = Memory::new(vec![]);
        let setting = find(&catalog, id);
        assert!(setting.is_blank() && !setting.recommended);
        let (result, record) = outcome(&mut system, setting);
        assert_eq!(result, Outcome::AlreadySet);
        assert!(record.entries.is_empty() && system.reads() == 0);
    }
}

fn list(links: &[(&str, &str)]) -> String {
    let links = links
        .iter()
        .map(|(name, address)| serde_json::json!({ "nazov": name, "adresa": address }));
    let links: Vec<_> = links.collect();
    serde_json::json!({ "priecinok": "Moje odkazy", "zoznam": links }).to_string()
}

#[test]
fn address_is_checked_strictly() {
    let check = |address: &str| Named::Homepage.check(address);
    for good in [
        "https://example.com",
        "HTTP://Example.com:8080/a?b=c#d",
        "https://príklad.example.org/ž",
        "http://server/priecinok",
        "http://192.0.2.1/",
        "http://[2001:db8::1]:8080/",
        "https://example.com/a@b?c=\"d\"",
    ] {
        assert_eq!(check(good), Ok(()), "{good}");
    }
    for (bad, part) in [
        ("", "Chýba adresa"),
        ("example.com", "začínať"),
        ("https:example.com", "začínať"),
        ("javascript:alert(1)", "začínať"),
        ("file:///C:/Windows/a.exe", "začínať"),
        ("ms-settings:storagesense", "začínať"),
        (" https://example.com", "začínať"),
        ("https://", "server"),
        ("https:///example.com", "server"),
        ("https://example..com", "server"),
        ("https://example.com:0", "server"),
        ("https://example.com:99999", "server"),
        ("https://example.com:+1", "server"),
        ("https://[::1", "server"),
        ("https://[example]", "server"),
        ("https://exa%6dple.com", "server"),
        ("https://meno:heslo@example.com", "meno ani heslo"),
        ("https://example.org@example.com/", "meno ani heslo"),
        ("https://example.org\\@example.com/", "znak"),
        ("https://example.com/a|b", "zvislá čiara"),
        ("https://example.com/|/about:config", "zvislá čiara"),
        ("https://example.com/a b", "medzera"),
        ("https://example.com/a\nb", "medzera"),
        ("https://example.com/\u{7}", "znak"),
        ("https://example.com/\u{202e}moc", "znak"),
    ] {
        let problem = check(bad).unwrap_err();
        assert!(
            problem.contains(part) && problem.ends_with('.'),
            "{bad}: {problem}"
        );
    }
    let long = |length: usize| format!("https://{}", "a".repeat(length - 8));
    assert!(check(&long(2000)).is_ok() && check(&long(2001)).is_err());
}

#[test]
fn list_is_checked_whole_and_the_wrong_link_is_told() {
    let good = ("Názov", "https://example.com");
    let wrong = |text: &str| Links::parse(text).unwrap_err();
    for (link, part) in [
        (("", good.1), "chýba názov"),
        ((" a", good.1), "medzeru"),
        (("a\u{200b}", good.1), "znak"),
        ((&*"a".repeat(81), good.1), "80 znakov"),
        (("a", "tajne"), "začínať"),
        (("a", "https://example.com/a|b"), "zvislá čiara"),
    ] {
        let wrong = wrong(&list(&[good, link]));
        assert_eq!(wrong.link, Some(1));
        assert!(wrong.text.starts_with("Odkaz č. 2: ") && wrong.text.contains(part));
        // Text ide aj do denníka.
        assert!(!wrong.text.contains("tajne"));
    }
    assert!(Links::parse(&list(&[good; 60])).is_ok());
    assert!(wrong(&list(&[good; 61])).text.contains("60"));
    assert!(wrong(&list(&[])).text.contains("aspoň jeden"));
    let folder = list(&[good]).replace("Moje odkazy", "");
    assert!(wrong(&folder).text.contains("Priečinok"));
    // Každý odkaz je v poriadku, spolu ich je priveľa.
    let long = format!("https://example.com/{}", "a".repeat(1900));
    assert!(Links::parse(&list(&[("a", &*long); 8])).is_ok());
    assert!(wrong(&list(&[("a", &*long); 9])).text.contains("pridlhý"));

    for text in [
        "",
        "[]",
        "{}",
        r#"{"priecinok":"A","zoznam":[],"kluc":"SOFTWARE"}"#,
        r#"{"priecinok":"A","zoznam":[{"nazov":"a","adresa":"https://example.com","deti":[]}]}"#,
        r#"{"priecinok":"A","zoznam":[{"nazov":"\ud800","adresa":"https://example.com"}]}"#,
    ] {
        assert!(wrong(text).text.contains("nedá prečítať"), "{text}");
    }
}

/// Úvodzovky ani zložené zátvorky v názve nevedia do zoznamu pre prehliadač nič pridať.
#[test]
fn browser_gets_exactly_the_links_that_were_written() {
    let catalog = real_catalog();
    let name = r#""},{"name":"x","url":"javascript:1"#;
    let text = list(&[(name, "https://example.com/?a=\"&b")]);
    let links = find(&catalog, LINKS).filled(Some(&text)).unwrap();
    let mut system = Memory::new(vec![]);
    outcome(&mut system, &links);
    let Some(State::Registry(Some(RegistryData::String(policy)))) = system.get(&chrome()) else {
        panic!("odkazy sa nezapísali");
    };
    let policy: serde_json::Value = serde_json::from_str(policy).unwrap();
    let expected = serde_json::json!([
        { "toplevel_name": "Moje odkazy" },
        { "name": name, "url": "https://example.com/?a=\"&b" }
    ]);
    assert_eq!(policy, expected);
}
