//! Skrytá časť očami útočníka, ktorý hovorí jej rečou.

use std::io::{ErrorKind, Write};
use std::time::Duration;

use zora_core::catalog::Scope;
use zora_core::state::Place;
use zora_helper::protocol::{MAX_REPLY, Reply, Request, SetReport, receive, send};

use crate::support::{
    Computer, EDGE, EXTENSIONS, Folder, HELP, PLAY, Random, Wire, catalog, start_helper,
};

const TIME: Duration = Duration::from_secs(5);

fn next(window: &mut Wire) -> std::io::Result<Reply> {
    receive(window, TIME, MAX_REPLY)
}

fn set(ids: &[&str]) -> Request {
    Request::Set(ids.iter().map(|id| (*id).to_owned()).collect())
}

/// Pošle žiadosť a prečíta všetko až do konca spojenia.
fn exchange(computer: &Computer, folder: &Folder, request: &Request) -> (Vec<Reply>, bool) {
    let (mut window, helper) = start_helper(computer, &folder.0);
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
    let folder = Folder::new("odmietnute");
    let computer = Computer::default();
    for ids in [
        &[][..],
        &[EXTENSIONS],
        &[EDGE, EXTENSIONS],
        &[EDGE, "pocitac.vymyslene"],
        &[EDGE, HELP, EDGE],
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
    let folder = Folder::new("jedna");
    let computer = Computer::default();
    let (replies, ok) = exchange(&computer, &folder, &set(&[EDGE, HELP]));
    assert!(ok);
    let [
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
    assert_eq!(folder.count(), 1);

    let (replies, ok) = exchange(&computer, &folder, &Request::Undo);
    assert!(ok && replies.last() == Some(&Reply::Finished));
    let undone =
        |reply: &&Reply| matches!(reply, Reply::Undone(result) if result.report.is_settled());
    assert_eq!(replies.iter().filter(undone).count(), 3);
    assert_eq!((computer.values().len(), folder.count()), (0, 0));

    // Niet čo vrátiť.
    let writes = computer.write_count();
    assert_eq!(
        exchange(&computer, &folder, &Request::Undo),
        (vec![Reply::Finished], true)
    );
    assert_eq!(
        exchange(&computer, &folder, &Request::Quit),
        (vec![Reply::Finished], true)
    );
    assert_eq!(computer.write_count(), writes);
}

#[test]
fn lost_window_stops_the_work_before_the_next_setting() {
    let folder = Folder::new("strata");
    let computer = Computer::default();
    let (mut window, helper) = start_helper(&computer, &folder.0);
    next(&mut window).unwrap();
    // Druhá strana správy vôbec nečíta: žiadosť pošle a hneď zmizne.
    let Wire { reader, mut writer } = window;
    drop(reader);
    let mut request = Vec::new();
    let text = format!(r#"{{"version":1,"message":{{"set":["{EDGE}","{HELP}","{PLAY}"]}}}}"#);
    request.extend_from_slice(&(text.len() as u32).to_le_bytes());
    request.extend_from_slice(text.as_bytes());
    writer.write_all(&request).unwrap();
    assert!(helper.join().unwrap().is_err());
    assert_eq!(computer.write_count(), 0);
    assert_eq!(folder.count(), 0);
}

#[test]
fn untrusted_folder_or_record_changes_nothing() {
    let computer = Computer::default();
    for request in [set(&[EDGE]), Request::Undo] {
        let (mut window, mut link) = Wire::pair();
        let mut system = computer.clone();
        let helper = std::thread::spawn(move || {
            let store = || Err("priečinok patrí inému kontu".to_owned());
            zora_helper::serve(&mut link, &mut system, &catalog(), &store)
        });
        next(&mut window).unwrap();
        send(&mut window, TIME, &request).unwrap();
        let mut refused = false;
        while let Ok(reply) = next(&mut window) {
            refused |= match reply {
                Reply::Refused(reason) => reason.contains("inému kontu"),
                Reply::Set(result) => matches!(
                    result.report,
                    SetReport::Failed { reason, restored: true } if reason.contains("inému kontu")
                ),
                _ => false,
            };
        }
        assert!(refused, "{request:?}");
        helper.join().unwrap().unwrap();
    }

    // Poškodený záznam sa nepoužije ani nezmaže.
    let folder = Folder::new("poskodeny");
    std::fs::write(folder.0.join("5.json"), "{}").unwrap();
    let (replies, _) = exchange(&computer, &folder, &Request::Undo);
    assert!(matches!(&replies[..], [Reply::Refused(_)]), "{replies:?}");
    assert_eq!(folder.count(), 1);
    assert_eq!(computer.write_count(), 0);
}

#[test]
fn forged_messages_never_reach_beyond_the_catalog() {
    let folder = Folder::new("nahoda");
    let computer = Computer::default();
    let allowed: Vec<Place> = catalog()
        .iter()
        .filter(|setting| setting.scope == Scope::Computer)
        .flat_map(|setting| &setting.operations)
        .filter_map(|operation| operation.place())
        .collect();
    let original = format!(r#"{{"version":1,"message":{{"set":["{EDGE}","{HELP}"]}}}}"#);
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
    let writes = computer.writes.lock().unwrap();
    assert!(!writes.is_empty() && writes.iter().all(|place| allowed.contains(place)));
}
