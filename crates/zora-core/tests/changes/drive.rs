//! Sieťový adresár ako disk: pravidlá, existujúce disky a údaje, neúspech v každom kroku
//! a podvrhnutý záznam.

use zora_core::apply::Outcome;
use zora_core::catalog::{Setting, embedded};
use zora_core::choice::{Choice, choose};
use zora_core::drive::{
    Connection, Drive, Field, Form, Letter, Login, Password, Server, SharePath, User, fill,
    free_letters,
};
use zora_core::plan::{Status, current, plan};
use zora_core::record::Record;
use zora_core::revert::RevertOutcome;
use zora_core::secret::Secret;
use zora_core::state::{Place, State};

use crate::memory::{Fault, Memory};
use crate::{find, outcome, undo};

const DRIVE: &str = "konto.sietovy-disk";
const PATH: &str = r"\\server\adresar";

fn letter(letter: char) -> Letter {
    Letter::try_from(letter).unwrap()
}

fn path(path: &str) -> SharePath {
    SharePath::try_from(path.to_owned()).unwrap()
}

fn user(name: &str) -> User {
    User::try_from(name.to_owned()).unwrap()
}

/// Vyplnená voľba, spoločná aj pre skúšky celého katalógu.
pub fn example() -> Drive {
    Drive {
        letter: letter('Z'),
        path: path(PATH),
        user: Some(user("meno")),
        password: Password::Typed,
    }
}

fn form(letter: &str, path: &str, user: &str, password: Password) -> Form {
    Form {
        letter: letter.to_owned(),
        path: path.to_owned(),
        user: user.to_owned(),
        password,
    }
}

fn disk(name: char) -> Place {
    Place::NetworkDrive(letter(name))
}

fn server(name: &str) -> Place {
    Place::NetworkLogin(Server::try_from(name.to_owned()).unwrap())
}

fn leads_to(text: &str, remembered: bool) -> State {
    State::NetworkDrive(Some(Connection {
        path: path(text),
        remembered,
    }))
}

fn login(name: &str, by_zora: bool) -> State {
    State::NetworkLogin(Some(Login {
        user: user(name),
        by_zora,
    }))
}

fn setting(drive: &Drive) -> Setting {
    let catalog = embedded().unwrap().settings;
    find(&catalog, DRIVE).with_drive(drive)
}

#[test]
fn only_an_ordinary_shared_folder_is_a_path() {
    for good in [
        PATH,
        r"\\server\adresar\podpriečinok",
        &format!("{PATH}$"),
        r"\\server\adresar\..a\b c",
    ] {
        assert_eq!(path(good).to_string(), good);
    }
    for server in ["a", "PC-01", "nas_2.example.com", "192.0.2.1", "1a"] {
        let good = path(&format!(r"\\{server}\Môj adresár"));
        assert_eq!(good.server().as_ref(), server);
    }
    let long = "x".repeat(300);
    for (bad, part) in [
        ("", "dvoma opačnými"),
        ("adresar", "dvoma opačnými"),
        ("//server/adresar", "dvoma opačnými"),
        (r"\server\adresar", "dvoma opačnými"),
        ("http://server/adresar", "dvoma opačnými"),
        (r"\\", "úplný"),
        (r"\\\", "úplný"),
        (r"\\server", "patrí ešte"),
        (r"\\server\", "patrí ešte"),
        (r"\\server\ ", "patrí ešte"),
        (r"\\server/adresar", "opačná"),
        (r"\\server\adresar\\b", "prázdna"),
        (r"\\server\adresar\", "prázdna"),
        (r"\\server\adresar\..", "bodku"),
        (r"\\server\adresar\..\b", "bodku"),
        (r"\\server\adresar\.", "bodku"),
        (r"\\server\adresar\... ", "bodku"),
        (r"\\server\adresar.", "bodku"),
        (r"\\server\adresar\a/../b", "opačná"),
        (r"\\server\adresar:b", "„:“"),
        (r"\\server\adresar?", "„?“"),
        (r"\\server\adresar*", "„*“"),
        ("\\\\server\\adresar\0", "nevidno"),
        ("\\\\server\\adresar\r\n", "nevidno"),
        ("\\\\server\\adresar\\\u{202e}b", "nevidno"),
        ("\\\\ser\u{200b}ver\\adresar", "nevidno"),
        (r"\\ser ver\adresar", "medzera"),
    ] {
        let problem = SharePath::try_from(bad.to_owned()).unwrap_err();
        assert!(problem.contains(part), "{bad:?}: {problem}");
    }
    // zariadenia, WebDAV, adresy, ktoré Windows číta inak, a adresáre pre správcov
    for (server, share, part) in [
        (".", "PhysicalDrive0", "zariadenia"),
        ("?", "UNC", "zariadenia"),
        ("?", "C:", "zariadenia"),
        ("server@SSL", "adresar", "WebDAV"),
        ("server@8080", "adresar", "WebDAV"),
        ("server", "DavWWWRoot", "WebDAV"),
        ("server", "davwwwroot", "WebDAV"),
        ("2001:db8::1", "adresar", "„:“"),
        ("192.0.2", "adresar", "štyri"),
        ("192.0.2.256", "adresar", "štyri"),
        ("192.0.2.01", "adresar", "štyri"),
        ("3221225985", "adresar", "štyri"),
        ("server.", "adresar", "úplný"),
        ("sérver", "adresar", "„é“"),
        ("server", "..", "bodku"),
        ("-server", "adresar", "úplný"),
        ("server", "C$", "správcom"),
        ("server", "admin$", "správcom"),
        ("server", "IPC$", "správcom"),
        ("server", long.as_str(), "80 znakov"),
        (long.as_str(), "adresar", "úplný"),
    ] {
        let bad = format!(r"\\{server}\{share}");
        let problem = SharePath::try_from(bad.clone()).unwrap_err();
        assert!(problem.contains(part), "{bad:?}: {problem}");
        assert!(!problem.contains(&bad));
    }
    let deep = format!(r"{PATH}\{}\{}", "a".repeat(200), "b".repeat(50));
    assert!(SharePath::try_from(deep).unwrap_err().contains("240"));
}

#[test]
fn letters_and_names_have_rules() {
    assert_eq!(Letter::try_from('z').unwrap().to_string(), "Z:");
    for bad in ['A', 'B', 'C', 'c', 'Ž', '1', ' ', '\0', '\\'] {
        assert!(Letter::try_from(bad).is_err(), "{bad}");
    }
    assert_eq!(Letter::all().count(), 23);
    for good in ["meno", "Žofia", r"server\meno", "meno@example.com", "a b"] {
        assert_eq!(user(good).to_string(), good);
    }
    for bad in [
        "",
        r"\meno",
        r"server\",
        r"a\b\c",
        "a/b",
        "a:b",
        "a*",
        " a",
        "a ",
        "a\0",
        "a\nb",
        "a\u{202e}b",
    ] {
        assert!(User::try_from(bad.to_owned()).is_err(), "{bad:?}");
    }
    // Windows veľkosť písmen nerozlišuje.
    assert_eq!(path(r"\\SERVER\Adresar"), path(PATH));
    assert_eq!(user("MENO"), user("meno"));
}

#[test]
fn form_is_cleaned_and_judged_by_field() {
    let system = Memory::new(vec![]);
    let typed = Password::Typed;
    let filled = form("z", " \\\\server\\adresar\\ ", " meno ", typed);
    assert_eq!(filled.check(&system), Ok(example()));
    let own = form("Z", PATH, "", Password::Missing).check(&system);
    assert!(own.unwrap().note().unwrap().contains("ktoré Windows už má"));
    let empty = form("Z", PATH, "meno", Password::Empty).check(&system);
    assert!(empty.unwrap().note().unwrap().contains("každý v sieti"));
    assert_eq!(example().note(), None);
    assert!(form("Z", " ", "", Password::Missing).is_empty());
    assert!(!form("Z", "", "", typed).is_empty());

    for (wrong, field, part) in [
        (form("Z", "", "meno", typed), Field::Path, "dvoma"),
        (form("C", PATH, "meno", typed), Field::Letter, "od D po Z"),
        (form("", PATH, "meno", typed), Field::Letter, "od D po Z"),
        (form("Z:", PATH, "meno", typed), Field::Letter, "od D po Z"),
        (form("Z", PATH, "", typed), Field::User, "aj meno"),
        (form("Z", PATH, "", Password::Empty), Field::User, "aj meno"),
        (form("Z", PATH, "a|b", typed), Field::User, "„|“"),
        (
            form("Z", PATH, "meno", Password::Missing),
            Field::Password,
            "Napíš heslo",
        ),
    ] {
        let problem = wrong.check(&system).unwrap_err();
        assert_eq!(problem.field, field, "{}", problem.text);
        assert!(problem.text.contains(part), "{}", problem.text);
    }
}

#[test]
fn what_already_exists_is_never_overwritten() {
    let check = |places: Vec<(Place, State)>, password| {
        form("Z", PATH, "meno", password).check(&Memory::new(places))
    };
    let typed = Password::Typed;
    let set = leads_to(r"\\SERVER\ADRESAR", true);
    for (places, field, part) in [
        (
            vec![(disk('Z'), leads_to(r"\\server\adresar\iny", true))],
            Field::Letter,
            "iný sieťový adresár",
        ),
        (
            vec![(disk('Z'), leads_to(PATH, false))],
            Field::Letter,
            "iba do odhlásenia",
        ),
        (vec![(disk('Y'), set.clone())], Field::Letter, "ako disk Y:"),
        (
            vec![(server("SERVER"), login("meno", false))],
            Field::User,
            "ich nemení",
        ),
        (
            vec![(server("server"), login("meno", true))],
            Field::User,
            "ich nemení",
        ),
        (
            vec![
                (disk('Z'), set.clone()),
                (server("server"), login("iny", true)),
            ],
            Field::User,
            "ich nemení",
        ),
    ] {
        let problem = check(places, typed).unwrap_err();
        assert_eq!(problem.field, field, "{}", problem.text);
        assert!(problem.text.contains(part), "{}", problem.text);
    }
    // To isté už nastavené: heslo netreba a nemení sa nič.
    let places = vec![(disk('Z'), set), (server("server"), login("MENO", false))];
    let drive = check(places.clone(), Password::Missing).unwrap();
    let mut system = Memory::new(places);
    let (result, record) = outcome(&mut system, &setting(&drive));
    assert_eq!((result, system.writes()), (Outcome::AlreadySet, 0));
    assert!(record.entries.is_empty());
}

#[test]
fn unreadable_letter_is_not_offered() {
    let system = Memory::new(vec![(disk('Y'), leads_to(PATH, true))])
        .with_fault(&disk('X'), Fault::DenyRead);
    let free: String = free_letters(&system).into_iter().map(char::from).collect();
    assert_eq!(free, "ZWVUTSRQPONMLKJIHGFED");
    let problem = form("X", r"\\server\adresar\b", "", Password::Missing).check(&system);
    assert!(problem.unwrap_err().text.contains("sa použiť nedá"));
}

#[test]
fn drive_and_its_data_belong_together() {
    let catalog = embedded().unwrap().settings;
    let system = Memory::new(vec![]);
    let pick = |ids: &[&str]| {
        let choices = ids.iter().map(|id| Choice {
            id: (*id).to_owned(),
            text: None,
        });
        choose(&system, &catalog, &choices.collect::<Vec<_>>()).unwrap()
    };
    let (secret, none) = (
        || Secret::new("tajne").unwrap(),
        || Secret::new("").unwrap(),
    );
    let good = form("Z", PATH, "meno", Password::Typed);
    let other = "konto.pripony-suborov";
    let mut settings = pick(&[other, DRIVE]);
    let drive = fill(&system, &mut settings, Some(&good), &secret());
    assert_eq!(drive, Ok(Some(example())));
    assert_eq!(settings[1].drive(), Some(&example()));
    assert_eq!(settings[1].operations.len(), 2);
    assert_eq!(fill(&system, &mut pick(&[other]), None, &none()), Ok(None));

    let missing = Form {
        password: Password::Empty,
        ..good.clone()
    };
    for (ids, form, secret) in [
        (&[DRIVE][..], None, none()),
        (&[DRIVE], Some(&good), none()),
        (&[DRIVE], Some(&missing), secret()),
        (&[other], Some(&good), secret()),
        (&[other], None, secret()),
    ] {
        let mut settings = pick(ids);
        let before = settings.clone();
        assert!(fill(&system, &mut settings, form, &secret).is_err());
        assert_eq!(settings, before);
    }
    // Bez mena si niet čo zapamätať.
    let own = form("Z", PATH, "", Password::Missing);
    let mut settings = pick(&[DRIVE]);
    fill(&system, &mut settings, Some(&own), &none()).unwrap();
    assert_eq!(settings[0].operations.len(), 1);
}

#[test]
fn blank_choice_changes_nothing() {
    let catalog = embedded().unwrap().settings;
    let blank = find(&catalog, DRIVE);
    assert!(blank.is_blank() && !blank.recommended);
    let mut system = Memory::new(vec![]);
    assert_eq!(outcome(&mut system, blank).0, Outcome::AlreadySet);
    assert_eq!(system.writes(), 0);
    assert!(current(&system, blank).is_empty());
}

/// Najprv sa človek prihlási a údaje sa zapamätajú, disk je až potom. Vracia sa opačne.
#[test]
fn login_comes_before_the_drive() {
    let mut system = Memory::new(vec![]);
    let filled = setting(&example());
    assert!(matches!(
        &plan(&system, [&filled])[0].status,
        Status::Change(changes) if changes.len() == 2
    ));
    let (result, record) = outcome(&mut system, &filled);
    assert_eq!(result, Outcome::Changed);
    assert_eq!(system.log, [server("server"), disk('Z')]);
    let record = Record::from_json(&record.to_json().unwrap()).unwrap();
    let catalog = embedded().unwrap().settings;
    assert_eq!(
        undo(&mut system, &catalog, &record),
        [RevertOutcome::Restored, RevertOutcome::Restored]
    );
    assert_eq!(system.log[2..], [disk('Z'), server("server")]);
    assert_eq!(system.get(&disk('Z')), Some(&State::NetworkDrive(None)));
}

#[test]
fn failure_in_any_step_leaves_nothing() {
    for (place, fault) in [
        (server("server"), Fault::DenyWritesAfter(0)),
        (server("server"), Fault::IgnoreWrites),
        (server("server"), Fault::BreakFirstWrite),
        (disk('Z'), Fault::DenyWritesAfter(0)),
        (disk('Z'), Fault::IgnoreWrites),
        (disk('Z'), Fault::BreakFirstWrite),
    ] {
        let mut system = Memory::new(vec![]).with_fault(&place, fault);
        let (result, record) = outcome(&mut system, &setting(&example()));
        assert!(
            matches!(result, Outcome::Failed { restored: true, .. }),
            "{place:?} {fault:?}: {result:?}"
        );
        assert!(record.entries.is_empty());
        let nothing = |place, nothing| system.get(&place).is_none_or(|now| *now == nothing);
        assert!(nothing(server("server"), State::NetworkLogin(None)));
        assert!(nothing(disk('Z'), State::NetworkDrive(None)));
    }
}

/// Vykonaná voľba na počítači, kde nič nebolo.
fn applied() -> (Memory, Record, Vec<Setting>) {
    let mut system = Memory::new(vec![]);
    let (_, record) = outcome(&mut system, &setting(&example()));
    (system, record, embedded().unwrap().settings)
}

#[test]
fn undo_takes_only_what_zora_left() {
    // Údaje medzitým niekto zmenil: disk sa odpojí, údaje ostanú.
    let (mut system, record, catalog) = applied();
    system.set(&server("server"), login("meno", false));
    let undone = undo(&mut system, &catalog, &record);
    assert_eq!(undone[0], RevertOutcome::Restored);
    assert!(matches!(undone[1], RevertOutcome::ChangedByOther { .. }));
    assert_eq!(system.get(&server("server")), Some(&login("meno", false)));

    // Písmeno medzitým vedie inam alebo je voľné.
    let (mut system, record, catalog) = applied();
    let other = leads_to(r"\\server\adresar\iny", true);
    system.set(&disk('Z'), other.clone());
    let undone = undo(&mut system, &catalog, &record);
    assert!(matches!(undone[0], RevertOutcome::ChangedByOther { .. }));
    assert_eq!(system.get(&disk('Z')), Some(&other));

    // Otvorené súbory: ostane disk aj údaje, aby sa dalo skúsiť znova.
    let (system, record, catalog) = applied();
    let mut system = system.with_fault(&disk('Z'), Fault::DenyWritesAfter(0));
    let undone = undo(&mut system, &catalog, &record);
    assert!(undone.iter().all(|o| matches!(o, RevertOutcome::Failed(_))));
    assert_eq!(system.get(&server("server")), Some(&login("meno", true)));
    system.repair();
    let undone = undo(&mut system, &catalog, &record);
    assert_eq!(undone, [RevertOutcome::Restored, RevertOutcome::Restored]);
}

#[test]
fn forged_record_cannot_reach_foreign_data() {
    let catalog = embedded().unwrap().settings;
    let forged = |setting: &str, place: Place, original: State, applied: State| {
        let mut record = Record::default();
        record.entries.push(zora_core::record::Entry {
            setting: setting.to_owned(),
            changes: vec![zora_core::record::Change {
                place,
                original,
                applied,
            }],
        });
        record
    };
    let (no_login, no_drive) = (State::NetworkLogin(None), State::NetworkDrive(None));
    let foreign = login("meno", false);
    let start = || {
        Memory::new(vec![
            (server("server"), foreign.clone()),
            (disk('Z'), leads_to(PATH, true)),
        ])
    };
    let mine = |state: &State| match state {
        State::NetworkLogin(_) => server("server"),
        _ => disk('Z'),
    };
    for (id, original, applied) in [
        // vraj nie sú od ZORY, alebo sa má niečo zapísať
        (DRIVE, no_login.clone(), foreign.clone()),
        (DRIVE, login("utocnik", true), login("meno", true)),
        (DRIVE, no_login.clone(), no_login.clone()),
        (DRIVE, no_drive.clone(), leads_to(PATH, false)),
        (
            DRIVE,
            leads_to(r"\\server\adresar\podvrh", true),
            leads_to(PATH, true),
        ),
        // iná voľba týmito miestami nehýbe
        (
            "konto.pripony-suborov",
            no_drive.clone(),
            leads_to(PATH, true),
        ),
    ] {
        let mut system = start();
        let record = forged(id, mine(&applied), original, applied);
        let undone = undo(&mut system, &catalog, &record);
        assert!(
            matches!(undone[..], [RevertOutcome::Rejected(_)]),
            "{undone:?}"
        );
        assert_eq!(system.writes(), 0);
    }
    // Údaje od iného programu sa nezhodujú ani vtedy, keď záznam tvrdí, že sú od ZORY.
    let mut system = start();
    let record = forged(DRIVE, server("server"), no_login, login("meno", true));
    let undone = undo(&mut system, &catalog, &record);
    assert!(matches!(undone[..], [RevertOutcome::ChangedByOther { .. }]));
    assert_eq!(system.writes(), 0);
    // Disk s inou cestou tiež nie.
    let other = leads_to(r"\\server\adresar\b", true);
    let record = forged(DRIVE, disk('Z'), no_drive, other);
    let undone = undo(&mut system, &catalog, &record);
    assert!(matches!(undone[..], [RevertOutcome::ChangedByOther { .. }]));

    // Písmeno, server, cesta ani meno mimo pravidiel sa zo záznamu neprečítajú vôbec.
    let (_, record, _) = applied();
    let text = record.to_json().unwrap();
    for (from, to) in [
        (r#""network-drive": "Z""#, r#""network-drive": "C""#),
        (r#""network-login": "server""#, r#""network-login": "*""#),
        (r#""network-login": "server""#, r#""network-login": "a\\b""#),
        (r"server\\adresar", r"server\\..\\adresar"),
        (r"server\\adresar", r"server\\C$"),
        (r#""user": "meno""#, r#""user": "me\u0000no""#),
        (r#""by_zora": true"#, r#""by_zora": true, "password": "x""#),
    ] {
        assert!(text.contains(from), "{from}:\n{text}");
        assert!(Record::from_json(&text.replace(from, to)).is_err(), "{to}");
    }
}
