//! Bod obnovenia: kedy vznikne, že je prvý a čo po ňom ostane po nehode.

use std::time::Duration;

use zora_core::catalog::Setting;
use zora_core::restore_point::Protection;
use zora_core::state::{Place, State};
use zora_helper::protocol::{MAX_REPLY, Reply, Request, SetReport, SetResult, receive, send};
use zora_helper::{Records, Session};

use crate::store::{FIRST, Store};
use crate::support::{
    Computer, EDGE, EXTENSIONS, HELP, TestFolder, catalog, choice, start_helper, start_with,
};

const POINT: &str = "pocitac.bod-obnovenia";
const TIME: Duration = Duration::from_secs(5);

fn computer(on: bool) -> Computer {
    let computer = Computer::default();
    let point = Some(false);
    computer.put(
        Place::RestorePoint,
        State::RestorePoint(Protection { on, point }),
    );
    computer
}

fn protection(computer: &Computer) -> (bool, bool) {
    match computer.get(&Place::RestorePoint) {
        Some(State::RestorePoint(own)) => (own.on, own.point == Some(true)),
        other => panic!("{other:?}"),
    }
}

fn request(ids: &[&str]) -> Request {
    Request::Set(ids.iter().map(|id| choice(id, None)).collect())
}

/// Čo skrytá časť odpovie na jednu žiadosť. Obsah programu jej nikto nepošle.
fn exchange(computer: &Computer, folder: &TestFolder, request: &Request) -> Vec<Reply> {
    let store = Store::default();
    let (mut window, helper) = start_with(computer, &folder.0, catalog(), &store);
    let mut replies = Vec::new();
    while let Ok(reply) = receive(&mut window, TIME, MAX_REPLY) {
        match reply {
            Reply::Ready => send(&mut window, TIME, request).unwrap(),
            Reply::Content(_) => break,
            reply => replies.push(reply),
        }
    }
    drop(window);
    let _ = helper.join().unwrap();
    replies
}

fn report<'a>(replies: &'a [Reply], id: &str) -> &'a SetReport {
    let mut results = replies.iter().filter_map(|reply| match reply {
        Reply::Set(result) if result.setting == id => Some(&result.report),
        _ => None,
    });
    results.next().expect(id)
}

#[test]
fn point_is_made_before_anything_else() {
    let folder = TestFolder::new("bod-prvy");
    let computer = computer(true);
    // Okno poradie neurčuje.
    let replies = exchange(&computer, &folder, &request(&[EDGE, HELP, POINT]));
    assert!(matches!(report(&replies, POINT), SetReport::Changed(_)));
    assert_eq!(computer.writes.lock().unwrap()[0], Place::RestorePoint);
    let started = replies.iter().filter_map(|reply| match reply {
        Reply::Started(id) => Some(id.as_str()),
        _ => None,
    });
    assert_eq!(started.collect::<Vec<_>>(), [POINT, EDGE, HELP]);
}

#[test]
fn point_is_not_made_when_nothing_changes() {
    let folder = TestFolder::new("bod-zbytocny");
    let computer = computer(false);
    let needless = |ids: &[&str]| {
        let before = computer.write_count();
        let replies = exchange(&computer, &folder, &request(ids));
        assert!(matches!(
            report(&replies, POINT),
            SetReport::NotApplicable(_)
        ));
        assert_eq!(computer.write_count(), before);
        assert_eq!(replies.last(), Some(&Reply::Finished));
    };
    needless(&[POINT]);
    exchange(&computer, &folder, &request(&[EDGE]));
    needless(&[POINT, EDGE]);
    assert_eq!((protection(&computer), folder.count()), ((false, false), 1));
}

/// Program mení počítač tiež, bod preto vznikne skôr, než sa na programy opýta okienko.
#[test]
fn point_is_made_before_programs() {
    let folder = TestFolder::new("bod-program");
    let computer = computer(true);
    let replies = exchange(&computer, &folder, &request(&[FIRST, POINT]));
    let place = |wanted: fn(&Reply) -> bool| replies.iter().position(wanted).unwrap();
    let point = place(|reply| matches!(reply, Reply::Set(_)));
    assert!(point < place(|reply| *reply == Reply::Confirming));
    assert_eq!(protection(&computer), (true, true));
}

#[test]
fn failed_point_does_not_stop_the_rest() {
    let folder = TestFolder::new("bod-chyba");
    let mut computer = computer(false);
    computer.denied = Some(Place::RestorePoint);
    let replies = exchange(&computer, &folder, &request(&[POINT, EDGE]));
    let point = report(&replies, POINT);
    assert!(matches!(point, SetReport::Failed { restored: true, .. }));
    assert!(matches!(report(&replies, EDGE), SetReport::Changed(_)));
}

/// Program aj jeho okno zanikne hneď po vytvorení bodu.
#[test]
fn interrupted_run_can_still_turn_the_protection_off() {
    let folder = TestFolder::new("bod-prerusenie");
    let computer = computer(false);
    let (mut window, helper) = start_with(&computer, &folder.0, catalog(), &Store::default());
    loop {
        match receive(&mut window, TIME, MAX_REPLY).unwrap() {
            Reply::Ready => send(&mut window, TIME, &request(&[POINT, EDGE])).unwrap(),
            Reply::Set(_) => break,
            _ => {}
        }
    }
    drop(window);
    let _ = helper.join().unwrap();
    assert_eq!(protection(&computer), (true, true));

    let record = folder.records().numbers().unwrap()[0];
    let close = false;
    let replies = exchange(&computer, &folder, &Request::Undo { record, close });
    assert_eq!(replies.last(), Some(&Reply::Finished));
    // Ochrana je ako predtým, bod ostal a záznam už netreba.
    assert_eq!((protection(&computer), folder.count()), ((false, true), 0));
}

/// Kvôli samotnému bodu sa Windows na povolenie nepýta.
#[test]
fn window_does_not_ask_for_rights_only_for_the_point() {
    let (account, shared) = (TestFolder::new("bod-konto"), TestFolder::new("bod-okno"));
    let (catalog, computer) = (catalog(), computer(true));
    let set = |ids: &[&str]| -> (Vec<SetResult>, usize) {
        let mut starts = 0;
        let mut session = Session {
            catalog: &catalog,
            system: Box::new(computer.clone()),
            account: Ok(account.records()),
            computer: Box::new(shared.records()),
            helper: Box::new(|| {
                starts += 1;
                Ok(Box::new(start_helper(&computer, &shared.0).0))
            }),
        };
        let find = |id: &&str| catalog.iter().find(|s| s.id == *id).unwrap();
        let settings: Vec<&Setting> = ids.iter().map(find).collect();
        let results = session.set(&settings, &mut |_| Vec::new(), &mut |_| {});
        drop(session);
        (results, starts)
    };
    let (results, starts) = set(&[POINT, EXTENSIONS]);
    assert!(matches!(results[0].report, SetReport::NotApplicable(_)));
    assert!(matches!(results[1].report, SetReport::Changed(_)));
    assert_eq!(
        (starts, shared.count(), protection(&computer)),
        (0, 0, (true, false))
    );
    let (results, starts) = set(&[POINT, EDGE]);
    assert!((results.iter()).all(|r| matches!(r.report, SetReport::Changed(_))));
    assert_eq!((starts, protection(&computer)), (1, (true, true)));
}
