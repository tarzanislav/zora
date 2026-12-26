//! Skrytá časť očami útočníka, ktorý hovorí jej rečou.

use std::io::{ErrorKind, Write};
use std::time::Duration;

use zora_core::browsers::Links;
use zora_core::catalog::Scope;
use zora_core::names::Named;
use zora_core::startup::{Item, Mark, Program, with_programs};
use zora_core::state::{Place, State};
use zora_helper::Records;
use zora_helper::protocol::{MAX_REPLY, Reply, Request, SetReport, UndoReport, receive, send};

use crate::store::Store;
use crate::support::{
    Computer, DRIVE, EDGE, EXTENSIONS, GROUP, HELP, NAME, PLAY, Random, TestFolder, Wire, catalog,
    choice, named, start_helper, start_with,
};

const TIME: Duration = Duration::from_secs(5);

fn next(window: &mut Wire) -> std::io::Result<Reply> {
    receive(window, TIME, MAX_REPLY)
}

fn set(ids: &[&str]) -> Request {
    Request::Set(ids.iter().map(|id| choice(id, None)).collect())
}

/// Žiadosť o vrátenie posledného behu.
fn undo(folder: &TestFolder) -> Request {
    let numbers = folder.records().numbers().unwrap();
    let record = numbers.into_iter().max().unwrap();
    Request::Undo {
        record,
        close: false,
    }
}

/// Žiadosť, po ktorej sa má záznam zmazať, aj keď sa niečo vrátiť nepodarí.
fn closing(record: u64) -> Request {
    let close = true;
    Request::Undo { record, close }
}

/// Pošle žiadosť a prečíta všetko až do konca spojenia.
fn exchange(computer: &Computer, folder: &TestFolder, request: &Request) -> (Vec<Reply>, bool) {
    exchange_with(computer, folder, &[], request)
}

/// To isté so skrytou časťou, ktorá v počítači našla tieto programy po štarte.
fn exchange_with(
    computer: &Computer,
    folder: &TestFolder,
    programs: &[Program],
    request: &Request,
) -> (Vec<Reply>, bool) {
    let settings = with_programs(&catalog(), programs);
    let (mut window, helper) = start_with(computer, &folder.0, settings, &Store::default());
    assert_eq!(next(&mut window).unwrap(), Reply::Ready);
    send(&mut window, TIME, request).unwrap();
    let mut replies = Vec::new();
    while let Ok(reply) = next(&mut window) {
        replies.push(reply);
    }
    (replies, helper.join().unwrap().is_ok())
}

#[test]
fn only_known_computer_settings_are_accepted() {
    let folder = TestFolder::new("odmietnute");
    let computer = Computer::default();
    for ids in [
        &[][..],
        &[EXTENSIONS],
        &[EDGE, EXTENSIONS],
        &[EDGE, "pocitac.vymyslene"],
        &[EDGE, HELP, EDGE],
        &[HELP, "pocitac.obrazovka-spanok", "pocitac.spanok-v-sieti"],
        &["pocitac.spanok-v-sieti", "pocitac.obrazovka-spanok"],
        &[""],
        &["POCITAC.edge-na-pozadi"],
        &["pocitac.edge-na-pozadi "],
        &["..\\..\\x.json"],
        &[r"HKLM\SOFTWARE\Policies"],
    ] {
        let (replies, ok) = exchange(&computer, &folder, &set(ids));
        assert_eq!((replies, ok), (vec![], false), "{ids:?}");
    }
    assert_eq!(computer.write_count(), 0);
    assert_eq!(folder.count(), 0);
}

#[test]
fn one_request_is_done_reported_and_then_it_ends() {
    let folder = TestFolder::new("jedna");
    let computer = Computer::default();
    let (replies, ok) = exchange(&computer, &folder, &set(&[EDGE, HELP]));
    assert!(ok);
    let [
        Reply::Record(number),
        Reply::Started(first),
        Reply::Set(edge),
        Reply::Started(second),
        Reply::Set(help),
        Reply::Finished,
    ] = &replies[..]
    else {
        panic!("{replies:?}");
    };
    assert_eq!([first, second], [EDGE, HELP]);
    assert!(matches!(&edge.report, SetReport::Changed(changes) if changes.len() == 2));
    assert!(matches!(&help.report, SetReport::Changed(changes) if changes.len() == 1));
    assert_eq!(folder.records().numbers().unwrap(), [*number]);

    let request = undo(&folder);
    let (replies, ok) = exchange(&computer, &folder, &request);
    assert!(ok && replies.last() == Some(&Reply::Finished));
    let undone =
        |reply: &&Reply| matches!(reply, Reply::Undone(result) if result.report.is_settled());
    assert_eq!(replies.iter().filter(undone).count(), 3);
    assert_eq!((computer.values().len(), folder.count()), (0, 0));

    // Niet čo vrátiť.
    let writes = computer.write_count();
    let (replies, _) = exchange(&computer, &folder, &request);
    assert!(matches!(&replies[..], [Reply::Refused(_)]), "{replies:?}");
    assert_eq!(computer.write_count(), writes);
}

/// Počítač so zapnutým zvukom a Zabezpečením Windows a program konta, ktorý skrytá časť nevidí.
fn with_startup() -> (Computer, Vec<Program>) {
    let computer = Computer::default();
    let mut programs = Vec::new();
    for (id, command) in [
        (AUDIO, r"C:\Program Files\Zvuk\zvuk.exe"),
        (SECURITY, r"%windir%\system32\SecurityHealthSystray.exe"),
        ("konto.run:Hudba", r"C:\hudba.exe"),
    ] {
        let item = Item::parse(id).unwrap();
        let on = State::Startup(Mark::read(None).unwrap());
        computer.put(Place::Startup(item.clone()), on);
        if id.starts_with("pocitac.") {
            programs.push(Program {
                item,
                on: true,
                command: command.to_owned(),
                installed: true,
                title: None,
                maker: None,
            });
        }
    }
    (computer, programs)
}

const AUDIO: &str = "pocitac.run:Zvuk";
const SECURITY: &str = "pocitac.run:SecurityHealth";

/// Okno si môže pýtať čokoľvek; vypne sa iba program, ktorý skrytá časť sama našla a ktorý počítač
/// nechráni.
#[test]
fn startup_program_is_switched_off_only_when_the_helper_found_it() {
    let folder = TestFolder::new("start");
    let (computer, programs) = with_startup();
    for id in [
        SECURITY,
        "pocitac.run:securityhealth",
        "pocitac.run32:SecurityHealth",
        "pocitac.priecinok:SecurityHealth.lnk",
        "pocitac.run:Nie je tu",
        r"pocitac.priecinok:..\..\Zora.exe",
    ] {
        let (replies, ok) = exchange_with(&computer, &folder, &programs, &set(&[id]));
        let refused = |reply: &Reply| match reply {
            Reply::Set(result) => matches!(result.report, SetReport::NotApplicable(_)),
            _ => false,
        };
        assert!(ok && replies.iter().any(refused), "{id}: {replies:?}");
    }
    // Program konta ani nezmyselné označenie neprejde vôbec, a s ním ani zvyšok žiadosti.
    for id in [
        "konto.run:Hudba",
        "pocitac.run:",
        "pocitac.run:a\u{202e}b",
        "pocitac.runonce:X",
        r"HKLM\Run:X",
    ] {
        let request = set(&[AUDIO, id]);
        let (replies, ok) = exchange_with(&computer, &folder, &programs, &request);
        assert_eq!((replies, ok), (vec![], false), "{id}");
    }
    assert_eq!((computer.write_count(), folder.count()), (0, 0));
    let (replies, _) = exchange_with(&computer, &folder, &programs, &set(&[AUDIO]));
    assert!(
        matches!(&replies[2], Reply::Set(done) if matches!(done.report, SetReport::Changed(_)))
    );

    // Vrátiť sa dá aj bez toho, aby ho ešte našla; odinštalovaný je vybavený.
    let place = Place::Startup(Item::parse(AUDIO).unwrap());
    computer.remove(&place);
    let (replies, ok) = exchange(&computer, &folder, &undo(&folder));
    let absent = |reply: &Reply| match reply {
        Reply::Undone(result) => matches!(result.report, UndoReport::Absent(_)),
        _ => false,
    };
    assert!(ok && replies.iter().any(absent), "{replies:?}");
    assert_eq!((computer.write_count(), folder.count()), (1, 0));
}

#[test]
fn text_is_judged_again_and_one_mistake_refuses_everything() {
    let folder = TestFolder::new("texty");
    let computer = Computer::with_names("STARY-PC", "WORKGROUP");
    let long = "A".repeat(16);
    let huge = "A".repeat(50_000);
    for (id, text) in [
        // text pri voľbe, ktorá ho nemá, a chýbajúci pri tej, ktorá ho mať musí
        (HELP, Some("SKUPINA")),
        (HELP, Some("")),
        (GROUP, None),
        (NAME, None),
        // neplatný a pridlhý
        (GROUP, Some("")),
        (GROUP, Some("MOJA SKUPINA")),
        (GROUP, Some(r"..\x")),
        (GROUP, Some("A & calc")),
        (GROUP, Some("SKUPINA\0")),
        (GROUP, Some(&long)),
        (GROUP, Some(&huge)),
        (NAME, Some("PC_01")),
        (NAME, Some("12345")),
        (NAME, Some("PČ-01")),
        (NAME, Some(&long)),
        // odkazy a stránka: iná adresa než http, meno v nej, cudzie pole, chýbajúci zoznam
        (HOMEPAGE, Some(r"C:\Windows\a.exe")),
        (HOMEPAGE, Some("https://meno@example.com")),
        (HOMEPAGE, None),
        (LINKS, None),
        (LINKS, Some("https://example.com")),
        (LINKS, Some(&links("javascript:alert(1)"))),
        (
            LINKS,
            Some(&links("https://example.com").replace("nazov", "kluc")),
        ),
        (LINKS, Some(&links(&format!("https://example.com/{huge}")))),
        // aplikácie konta odoberá iba okno, skrytá časť ich nepozná
        ("aplikacia.solitaire", None),
        // rovnako ako dnešný počítač a dnešná skupina
        (GROUP, Some("stary-pc")),
        (NAME, Some("Workgroup")),
    ] {
        let request = Request::Set(vec![choice(EDGE, None), choice(id, text)]);
        let answer = exchange(&computer, &folder, &request);
        assert_eq!(answer, (vec![], false), "{id} {text:?}");
    }
    let same = vec![choice(GROUP, Some("PC-01")), choice(NAME, Some("pc-01"))];
    let twice = vec![choice(NAME, Some("PC-01")), choice(NAME, Some("PC-02"))];
    for choices in [same, twice] {
        let answer = exchange(&computer, &folder, &Request::Set(choices));
        assert_eq!(answer, (vec![], false));
    }
    assert_eq!((computer.write_count(), folder.count()), (0, 0));

    let good = vec![choice(GROUP, Some("SKUPINA")), choice(NAME, Some("PC-01"))];
    let (_, ok) = exchange(&computer, &folder, &Request::Set(good));
    assert!(ok);
    assert_eq!(computer.get(&Place::Workgroup), Some(named("SKUPINA")));
    assert_eq!(computer.get(&Place::ComputerName), Some(named("PC-01")));
    // starý názov ešte platí, a predsa sa vrátenie podarí
    let (_, ok) = exchange(&computer, &folder, &undo(&folder));
    assert!(ok);
    assert_eq!(computer.get(&Place::Workgroup), Some(named("WORKGROUP")));
    assert_eq!(computer.get(&Place::ComputerName), Some(named("STARY-PC")));
}

#[test]
fn lost_window_stops_the_work_before_the_next_setting() {
    let folder = TestFolder::new("strata");
    let computer = Computer::default();
    let (mut window, helper) = start_helper(&computer, &folder.0);
    next(&mut window).unwrap();
    // Druhá strana správy vôbec nečíta: žiadosť pošle a hneď zmizne.
    let Wire { reader, mut writer } = window;
    drop(reader);
    let mut request = Vec::new();
    let text = format!(
        r#"{{"version":5,"message":{{"set":[{{"id":"{EDGE}","text":null}},{{"id":"{HELP}","text":null}},{{"id":"{PLAY}","text":null}}]}}}}"#
    );
    request.extend_from_slice(&(text.len() as u32).to_le_bytes());
    request.extend_from_slice(text.as_bytes());
    writer.write_all(&request).unwrap();
    assert!(helper.join().unwrap().is_err());
    assert_eq!(computer.write_count(), 0);
    assert_eq!(folder.count(), 0);
}

#[test]
fn unusable_records_change_nothing() {
    // Na mieste priečinka je súbor, takže sa záznam nedá ani založiť, ani prečítať.
    let folder = TestFolder::new("bez-zaznamu");
    let computer = Computer::default();
    let file = TestFolder(folder.0.join("subor"));
    std::fs::write(&file.0, "").unwrap();
    let (replies, ok) = exchange(&computer, &file, &set(&[EDGE]));
    assert!(ok);
    assert!(
        matches!(&replies[1], Reply::Set(result) if matches!(
            result.report, SetReport::Failed { restored: true, .. })),
        "{replies:?}"
    );
    let (replies, _) = exchange(&computer, &file, &closing(5));
    assert!(matches!(&replies[..], [Reply::Refused(_)]), "{replies:?}");

    // Poškodený záznam sa nepoužije ani nezmaže. Prázdny ho nezakryje.
    let folder = TestFolder::new("poskodeny");
    std::fs::write(folder.0.join("5.json"), "{}").unwrap();
    std::fs::write(folder.0.join("6.json"), "").unwrap();
    for record in [5, 6] {
        let (replies, _) = exchange(&computer, &folder, &closing(record));
        assert!(matches!(&replies[..], [Reply::Refused(_)]), "{replies:?}");
    }
    assert_eq!((folder.count(), computer.write_count()), (2, 0));
}

/// Číslo od okna nevyberá, čo sa vráti: iné než posledné sa odmietne.
#[test]
fn only_the_last_run_can_be_returned() {
    let folder = TestFolder::new("posledny");
    let computer = Computer::default();
    let mut runs = Vec::new();
    for id in [EDGE, HELP] {
        exchange(&computer, &folder, &set(&[id]));
        runs.push(undo(&folder));
    }
    // Skrytá časť, ktorú niekto ukončil hneď po začatí behu, nechá prázdny záznam.
    let empty = zora_helper::begin(&folder.records()).unwrap();
    let set = computer.values();
    let foreign = [0, 1, empty, u64::MAX].map(closing);
    for request in foreign.iter().chain(&runs[..1]) {
        let (replies, _) = exchange(&computer, &folder, request);
        assert!(matches!(&replies[..], [Reply::Refused(_)]), "{request:?}");
    }
    assert_eq!((computer.values(), folder.count()), (set, 3));
    for request in runs.iter().rev() {
        let (replies, _) = exchange(&computer, &folder, request);
        assert_eq!(replies.last(), Some(&Reply::Finished), "{request:?}");
    }
    assert!(computer.values().is_empty());
}

/// Sieťový disk patrí kontu. S právami správcu by bol vo svete iného konta a skrytá časť by držala
/// heslo, ktoré k nej nemá prísť.
#[test]
fn network_drive_never_reaches_the_helper() {
    let folder = TestFolder::new("disk");
    let computer = Computer::default();
    for choices in [
        vec![choice(DRIVE, None)],
        vec![choice(EDGE, None), choice(DRIVE, None)],
        vec![choice(DRIVE, Some(r"\\server\adresar"))],
    ] {
        let refused = exchange(&computer, &folder, &Request::Set(choices));
        assert_eq!(refused, (vec![], false));
    }
    assert_eq!((computer.write_count(), folder.count()), (0, 0));
}

#[test]
fn forged_messages_never_reach_beyond_the_catalog() {
    let folder = TestFolder::new("nahoda");
    let computer = Computer::with_names("PC-01", "WORKGROUP");
    let allowed: Vec<Place> = catalog()
        .iter()
        .filter(|setting| setting.scope == Scope::Computer)
        .flat_map(|setting| &setting.operations)
        .filter_map(|operation| operation.place())
        .collect();
    let original = format!(
        r#"{{"version":5,"message":{{"set":[{{"id":"{EDGE}","text":null}},{{"id":"{GROUP}","text":"SKUPINA"}}]}}}}"#
    );
    let mut random = Random(0x0BAD_5EED);
    let mut accepted = 0;
    for _ in 0..3_000 {
        let mut text = original.clone().into_bytes();
        for _ in 0..random.below(3) {
            let place = random.below(text.len());
            match random.below(3) {
                0 => text[place] = random.next() as u8,
                1 => drop(text.remove(place)),
                _ => text.insert(place, b"\"[]{},:0a."[random.below(10)]),
            }
        }
        let (mut window, helper) = start_helper(&computer, &folder.0);
        next(&mut window).unwrap();
        window
            .write_all(&(text.len() as u32).to_le_bytes())
            .unwrap();
        window.write_all(&text).unwrap();
        while next(&mut window).is_ok() {}
        match helper.join().expect("skrytá časť spadla") {
            Ok(()) => accepted += 1,
            Err(error) => assert_eq!(error.kind(), ErrorKind::InvalidData),
        }
    }
    // Časť správ ostala nezmenená, takže sa skúšala aj cesta dnu.
    assert!((500..2_500).contains(&accepted), "{accepted}");
    // Aj pozmenený text musel spĺňať pravidlá.
    let Some(State::Name(group)) = computer.get(&Place::Workgroup) else {
        panic!("skupina zmizla");
    };
    assert_eq!(Named::Workgroup.check(&group.0), Ok(()));
    let writes = computer.writes.lock().unwrap();
    assert!(!writes.is_empty() && writes.iter().all(|place| allowed.contains(place)));
}

const LINKS: &str = "pocitac.odkazy";
const HOMEPAGE: &str = "pocitac.domovska-stranka";

fn links(address: &str) -> String {
    format!(r#"{{"priecinok":"A","zoznam":[{{"nazov":"a","adresa":"{address}"}}]}}"#)
}

/// Najdlhší zoznam, aký okno prijme, sa zmestí do žiadosti aj s ostatnými voľbami a vráti sa.
#[test]
fn longest_list_of_links_fits_into_the_request() {
    let folder = TestFolder::new("odkazy");
    let computer = Computer::default();
    // Úvodzovky sa v žiadosti aj v zozname predlžujú najviac.
    let link = |name: &str| {
        let quotes = "\"".repeat(210);
        serde_json::json!({ "nazov": name, "adresa": format!("https://example.com/{quotes}") })
    };
    let list = |count: usize| {
        let links: Vec<_> = (0..count).map(|n| link(&n.to_string())).collect();
        serde_json::json!({ "priecinok": "A", "zoznam": links }).to_string()
    };
    let longest = (1..60)
        .rev()
        .map(list)
        .find(|text| Links::parse(text).is_ok());
    let longest = longest.unwrap();
    assert!(longest.len() > 15_000, "{}", longest.len());
    let request = Request::Set(vec![choice(EDGE, None), choice(LINKS, Some(&longest))]);
    let (replies, ok) = exchange(&computer, &folder, &request);
    assert!(ok, "{replies:?}");
    assert!(computer.write_count() > 6);
    let (_, ok) = exchange(&computer, &folder, &undo(&folder));
    assert!(ok && folder.count() == 0 && computer.values().is_empty());
}
