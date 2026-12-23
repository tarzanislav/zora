//! Okno: rozdelenie volieb, spojenie výsledkov a nehody skrytej časti.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use zora_core::catalog::Setting;
use zora_core::drive::{Form, Password};
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};
use zora_helper::protocol::{
    MAX_REQUEST, Reply, Request, SetReport, SetResult, UndoReport, receive, send,
};
use zora_helper::{Folder, Link, Records, Session, begin};

use crate::support::{
    Computer, DRIVE, EDGE, EXTENSIONS, HELP, PLAY, TestFolder, Wire, catalog, choice, start_helper,
};

const ANIMATIONS: &str = "konto.bez-animacii";
/// Voľby konta, ktoré menia iba register.
const ICONS: &str = "konto.ikony-na-ploche";
const ADS: &str = "konto.bez-reklam";
const REFUSED: &str = "práva správcu neboli potvrdené";
const TIME: Duration = Duration::from_secs(5);

/// Počítač s priečinkami na záznamy, na ktorom beží okno aj skrytá časť.
struct Bench {
    catalog: Vec<Setting>,
    computer: Computer,
    account: TestFolder,
    shared: TestFolder,
    starts: Cell<usize>,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self {
            catalog: catalog(),
            computer: Computer::default(),
            account: TestFolder::new(&format!("{name}-konto")),
            shared: TestFolder::new(&format!("{name}-pocitac")),
            starts: Cell::new(0),
        }
    }

    fn session(&self) -> Session<'_> {
        Session {
            catalog: &self.catalog,
            system: Box::new(self.computer.clone()),
            account: Ok(self.account.records()),
            computer: Box::new(self.shared.records()),
            helper: Box::new(|| {
                self.starts.set(self.starts.get() + 1);
                Ok(Box::new(start_helper(&self.computer, &self.shared.0).0))
            }),
        }
    }

    fn set(&self, session: &mut Session<'_>, ids: &[&str]) -> Vec<SetResult> {
        let find = |id: &&str| self.catalog.iter().find(|s| s.id == *id).unwrap();
        let settings: Vec<&Setting> = ids.iter().map(find).collect();
        let results = session.set(&settings, &mut |_| Vec::new(), &mut |_| {});
        let order: Vec<&str> = results.iter().map(|r| r.setting.as_str()).collect();
        assert_eq!(order, ids);
        results
    }
}

fn changed(result: &SetResult) -> bool {
    matches!(result.report, SetReport::Changed(_))
}

/// Skrytá časť, ktorá sa správa podľa scenára `act`.
fn scripted(act: fn(&mut Wire)) -> Result<Box<dyn Link>, String> {
    let (window, mut link) = Wire::pair().unwrap();
    std::thread::spawn(move || act(&mut link));
    Ok(Box::new(window))
}

#[test]
fn settings_are_split_and_results_come_back_in_order() {
    let bench = Bench::new("rozdelenie");
    let mut session = bench.session();
    // „Bez animácií“ sa tohto počítača netýka, voľby sú schválne pomiešané.
    let ids = [EDGE, EXTENSIONS, HELP, ANIMATIONS, PLAY];
    let results = bench.set(&mut session, &ids);
    assert_eq!(
        results.iter().map(changed).collect::<Vec<_>>(),
        [true, true, true, false, true]
    );
    assert!(matches!(results[3].report, SetReport::NotApplicable(_)));
    assert_eq!(bench.starts.get(), 1);
    assert_eq!((bench.account.count(), bench.shared.count()), (1, 1));

    // Druhý beh: niet čo meniť, práva správcu sa nepýtajú a prázdny záznam neostane.
    let results = bench.set(&mut session, &ids);
    assert!(results.iter().all(|r| !changed(r)));
    assert_eq!(bench.starts.get(), 1);
    assert_eq!((bench.account.count(), bench.shared.count()), (1, 1));

    let records: Vec<usize> = session
        .last()
        .records()
        .map(|record| record.entries.len())
        .collect();
    assert_eq!(records, [3, 1]);
    let undone = session.undo(false, &mut |_| {});
    assert!(undone.problems.is_empty());
    assert!(
        undone
            .results
            .iter()
            .all(|r| r.report == UndoReport::Restored)
    );
    assert_eq!(undone.results.len(), 5);
    assert_eq!(bench.starts.get(), 2);
    assert!(bench.computer.values().is_empty());
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 0));

    assert!(session.undo(false, &mut |_| {}).results.is_empty());
    assert_eq!(bench.starts.get(), 2);
}

#[test]
fn repeated_setting_is_done_once() {
    let bench = Bench::new("opakovanie");
    let mut session = bench.session();
    let results = bench.set(&mut session, &[EDGE, EXTENSIONS, EDGE, EXTENSIONS]);
    assert!(results.iter().all(changed));
    assert_eq!(bench.computer.write_count(), 3);
}

#[test]
fn undo_takes_only_the_last_run() {
    let bench = Bench::new("behy");
    let mut session = bench.session();
    bench.set(&mut session, &[EDGE, EXTENSIONS]);
    bench.set(&mut session, &[HELP]);
    let after_two = bench.computer.values().len();
    // Vypne ho iný program, takže tretí beh zmení iba konto.
    let place =
        zora_core::state::Place::Explorer(zora_core::catalog::ExplorerOption::ShowFileExtensions);
    let hidden = zora_core::state::State::Switch(false);
    zora_core::system::System::write(&mut bench.computer.clone(), &place, &hidden).unwrap();
    bench.set(&mut session, &[EXTENSIONS]);
    assert_eq!(bench.starts.get(), 2);

    let undone = |session: &mut Session<'_>| {
        let undone = session.undo(false, &mut |_| {});
        assert!(undone.problems.is_empty());
        undone
            .results
            .into_iter()
            .map(|r| r.setting)
            .collect::<Vec<_>>()
    };
    assert_eq!(undone(&mut session), [EXTENSIONS]);
    assert_eq!(bench.starts.get(), 2, "počítač k tretiemu behu nepatrí");
    assert_eq!(bench.computer.values().len(), after_two - 1);
    assert_eq!(undone(&mut session), [HELP]);
    assert_eq!(undone(&mut session), [EXTENSIONS, EDGE, EDGE]);
    assert!(bench.computer.values().is_empty());
}

#[test]
fn refused_rights_leave_the_computer_alone_but_not_the_account() {
    let bench = Bench::new("uac");
    let mut session = bench.session();
    session.helper = Box::new(|| Err(REFUSED.to_owned()));
    let results = bench.set(&mut session, &[EDGE, EXTENSIONS, HELP]);
    for index in [0, 2] {
        assert_eq!(
            results[index].report,
            SetReport::Skipped(REFUSED.to_owned())
        );
    }
    assert!(changed(&results[1]));
    assert_eq!(bench.computer.write_count(), 1);

    // Iba voľba počítača a odmietnutie: po behu neostane nič.
    session.undo(false, &mut |_| {});
    bench.set(&mut session, &[EDGE]);
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 0));

    // Odmietnutie pri vrátení: konto sa vráti, záznam počítača však ostane a dá sa dokončiť.
    let mut session = bench.session();
    bench.set(&mut session, &[EDGE, EXTENSIONS]);
    session.helper = Box::new(|| Err(REFUSED.to_owned()));
    let undone = session.undo(false, &mut |_| {});
    assert_eq!(undone.problems, [REFUSED]);
    assert_eq!(undone.results.len(), 1);
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 1));
    let undone = bench.session().undo(false, &mut |_| {});
    assert!(undone.problems.is_empty());
    assert_eq!(undone.results.len(), 2);
    assert!(bench.computer.values().is_empty());
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 0));
}

#[test]
fn crash_of_the_helper_is_told_truthfully() {
    let bench = Bench::new("pad");
    let mut session = bench.session();
    session.helper = Box::new(|| {
        scripted(|link| {
            send(link, TIME, &Reply::Ready).unwrap();
            let request: Request = receive(link, TIME, MAX_REQUEST).unwrap();
            assert_eq!(
                request,
                Request::Set([EDGE, HELP, PLAY].map(|id| choice(id, None)).to_vec())
            );
            let done = SetResult {
                setting: EDGE.to_owned(),
                report: SetReport::AlreadySet,
                left_out: vec![],
            };
            for reply in [
                Reply::Started(EDGE.to_owned()),
                Reply::Set(done),
                Reply::Started(HELP.to_owned()),
            ] {
                send(link, TIME, &reply).unwrap();
            }
        })
    });
    let results = bench.set(&mut session, &[EDGE, HELP, PLAY, EXTENSIONS]);
    assert_eq!(results[0].report, SetReport::AlreadySet);
    assert!(
        matches!(&results[1].report, SetReport::Failed { reason, restored: false }
            if reason.contains("mohla ostať zmenená"))
    );
    assert!(matches!(&results[2].report, SetReport::Skipped(_)));
    assert!(changed(&results[3]));
    assert_eq!(bench.account.count(), 1);
}

#[test]
fn strange_helper_is_not_believed() {
    let strange: [fn(&mut Wire); 5] = [
        |_| {},
        |link| send(link, TIME, &Reply::Finished).unwrap(),
        |link| {
            send(link, TIME, &Reply::Ready).unwrap();
            send(link, TIME, &Reply::Ready).unwrap();
        },
        |link| {
            send(link, TIME, &Reply::Ready).unwrap();
            // výsledok voľby konta skrytej časti nepatrí
            let result = SetResult {
                setting: EXTENSIONS.to_owned(),
                report: SetReport::AlreadySet,
                left_out: vec![],
            };
            send(link, TIME, &Reply::Set(result)).unwrap();
            send(link, TIME, &Reply::Finished).unwrap();
        },
        |link| std::io::Write::write_all(link, b"\x05\0\0\0{}{}{}").unwrap(),
    ];
    for act in strange {
        let bench = Bench::new("cudzia");
        let mut session = bench.session();
        session.helper = Box::new(move || scripted(act));
        let results = bench.set(&mut session, &[EDGE, EXTENSIONS]);
        assert!(matches!(results[0].report, SetReport::Skipped(_)));
        assert!(changed(&results[1]));
    }
}

#[test]
fn elevated_window_skips_the_account_and_writes_nothing_there() {
    let bench = Bench::new("zvysene");
    let mut session = bench.session();
    session.account = Err("spusti ZORU obyčajným dvojklikom".to_owned());
    let results = bench.set(&mut session, &[EXTENSIONS, EDGE]);
    assert!(
        matches!(&results[0].report, SetReport::Skipped(reason) if reason.contains("dvojklikom"))
    );
    assert!(changed(&results[1]));
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 1));
    let undone = session.undo(false, &mut |_| {});
    assert_eq!(undone.results.len(), 2);
    assert_eq!(undone.problems.len(), 1);
    assert!(bench.computer.values().is_empty());
}

#[test]
fn unusable_computer_records_are_reported_and_left_alone() {
    let bench = Bench::new("podozrive");
    let mut session = bench.session();
    bench.set(&mut session, &[EDGE, EXTENSIONS]);
    std::fs::write(bench.shared.0.join("9999999999999999.json"), "x").unwrap();
    let undone = session.undo(false, &mut |_| {});
    assert_eq!(undone.problems.len(), 1);
    assert_eq!(undone.results.len(), 1);
    assert_eq!(bench.starts.get(), 1);
    assert_eq!((bench.account.count(), bench.shared.count()), (0, 2));
}

/// Každý beh sa vráti celý a v správnom poradí, aj keď hodiny medzi behmi skočia. Voľby konta
/// a počítača sú v ňom schválne zvlášť aj spolu a posledný nemá záznam konta vôbec.
#[test]
fn moved_clock_neither_splits_nor_reorders_runs() {
    let runs = [&[EXTENSIONS][..], &[EDGE], &[ICONS], &[HELP, ADS], &[PLAY]];
    for name in ["hodiny-konto", "hodiny-pocitac"] {
        let bench = Bench::new(name);
        // Predošlý beh jednej časti sa začal s hodinami o sedem hodín vpredu a skončil pádom.
        let folder = if name.ends_with("konto") {
            &bench.account
        } else {
            &bench.shared
        };
        let now = begin(&folder.records()).unwrap();
        assert!(folder.records().claim(now + 7 * 3_600_000).unwrap());
        for run in runs {
            let mut session = bench.session();
            if run == [PLAY] {
                session.account = Err("beh bez záznamu konta".to_owned());
            }
            assert!(bench.set(&mut session, run).iter().all(changed));
        }
        for run in runs.iter().rev() {
            let undone = bench.session().undo(false, &mut |_| {});
            assert!(undone.problems.is_empty(), "{:?}", undone.problems);
            let mut returned: Vec<_> = undone.results.iter().map(|r| &*r.setting).collect();
            returned.dedup();
            returned.sort_unstable_by(|a, b| b.cmp(a));
            assert_eq!(returned, *run, "{name}");
        }
        assert!(bench.computer.values().is_empty());
    }
}

/// Počítač, ktorý drží heslo, kým ho okno nezahodí.
struct Holder {
    inner: Computer,
    password: Rc<Cell<bool>>,
}

impl System for Holder {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.inner.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.inner.read(place)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.inner.write(place, state)
    }

    fn forget_password(&mut self) {
        self.password.set(false);
    }
}

/// Kým človek odpovedá na otázku Windows, disk už je pripojený a heslo v pamäti nie je. Vráti sa
/// potom všetko spolu, aj keby program počas otázky niekto ukončil.
#[test]
fn password_does_not_wait_for_the_windows_question() {
    let form = Form {
        letter: "Z".to_owned(),
        path: r"\\server\adresar".to_owned(),
        user: "meno".to_owned(),
        password: Password::Typed,
    };
    for refused in [false, true] {
        let bench = Bench::new(&format!("heslo-{refused}"));
        let drive = form.check(&bench.computer).unwrap();
        let find = |id: &str| bench.catalog.iter().find(|s| s.id == id).unwrap();
        let drive = find(DRIVE).with_drive(&drive);
        let password = Rc::new(Cell::new(true));
        let mut session = bench.session();
        session.system = Box::new(Holder {
            inner: bench.computer.clone(),
            password: Rc::clone(&password),
        });
        session.helper = Box::new(|| {
            assert!(!password.get(), "heslo čaká na odpoveď");
            // Z voľby konta je zapísaný iba disk, ostatné prídu až po otázke.
            let last = bench.session().last();
            let entries = last.records().flat_map(|record| &record.entries);
            let entries: Vec<&str> = entries.map(|entry| entry.setting.as_str()).collect();
            assert_eq!(entries, [DRIVE]);
            if refused {
                return Err(REFUSED.to_owned());
            }
            Ok(Box::new(start_helper(&bench.computer, &bench.shared.0).0))
        });
        let settings = [find(EXTENSIONS), find(EDGE), &drive];
        let results = session.set(&settings, &mut |_| Vec::new(), &mut |_| {});
        let order: Vec<&str> = results.iter().map(|r| r.setting.as_str()).collect();
        assert_eq!(order, [EXTENSIONS, EDGE, DRIVE]);
        let done: Vec<bool> = results.iter().map(changed).collect();
        assert_eq!(done, [true, !refused, true]);
        assert_eq!(bench.account.count(), 1);

        let undone = bench.session().undo(false, &mut |_| {});
        assert!(undone.problems.is_empty(), "{:?}", undone.problems);
        assert_eq!(undone.results.len(), if refused { 3 } else { 5 });
        assert!(bench.computer.values().is_empty());
        assert_eq!((bench.account.count(), bench.shared.count()), (0, 0));
    }
}

/// Program môže niekto ukončiť hneď po začatí behu, a to v oboch častiach.
#[test]
fn empty_record_after_a_crash_hides_nothing() {
    let bench = Bench::new("prazdny");
    let mut session = bench.session();
    session.account = Err("beh bez záznamu konta".to_owned());
    bench.set(&mut session, &[EDGE]);
    begin(&bench.shared.records()).unwrap();
    begin(&bench.account.records()).unwrap();
    let mut session = bench.session();
    let last = session.last();
    assert!(last.needs_rights() && last.time().is_some());
    assert_eq!(session.preview_undo(&last).len(), 2);
    assert!(session.undo(false, &mut |_| {}).problems.is_empty());
    assert!(bench.computer.values().is_empty());
    assert_eq!(session.last().time(), None);
}

/// Čo sa vrátiť nedá, smie zakrývať skoršie behy iba dovtedy, kým človek beh neuzavrie.
#[test]
fn run_that_cannot_be_returned_is_closed_only_on_request() {
    let bench = Bench::new("uzavretie");
    let mut session = bench.session();
    bench.set(&mut session, &[EDGE, EXTENSIONS]);
    bench.set(&mut session, &[HELP, ADS]);
    // Voľba, ktorú novšia ZORA už nepozná, v oboch záznamoch posledného behu.
    for folder in [&bench.shared, &bench.account] {
        let records = folder.records();
        let number = records.numbers().unwrap().into_iter().max().unwrap();
        let mut record = records.load(number).unwrap();
        let mut unknown = record.entries[0].clone();
        unknown.setting = "pocitac.zrusena".to_owned();
        record.entries.push(unknown);
        records.save(number, &record).unwrap();
    }
    let files = || (bench.account.count(), bench.shared.count());
    for _ in 0..2 {
        let undone = session.undo(false, &mut |_| {});
        let left = undone.results.iter().filter(|r| !r.report.is_settled());
        assert_eq!(left.count(), 1 + 10);
        assert_eq!(files(), (2, 2));
    }
    // Bez potvrdených práv sa uzavrie iba časť konta.
    session.helper = Box::new(|| Err(REFUSED.to_owned()));
    let undone = session.undo(true, &mut |_| {});
    assert_eq!(
        (undone.problems, files()),
        (vec![REFUSED.to_owned()], (1, 2))
    );
    let mut session = bench.session();
    assert!(session.undo(true, &mut |_| {}).problems.is_empty());
    assert_eq!(files(), (1, 1));
    let undone = session.undo(false, &mut |_| {});
    assert_eq!(undone.results.len(), 3);
    assert!(bench.computer.values().is_empty());
    assert_eq!(files(), (0, 0));
}

#[test]
fn order_of_runs_survives_a_wrong_clock() {
    let folder = TestFolder::new("hodiny");
    let records = folder.records();
    let first = begin(&records).unwrap();
    let future = first + 1_000_000_000;
    assert!(records.claim(future).unwrap());
    assert_eq!(begin(&records).unwrap(), future + 1);
    // Cudzie názvy sa nepočítajú.
    for name in [
        "9999999999999999.txt",
        "x.json",
        "-1.json",
        "099999999999999.json",
        "+9999999999999999.json",
    ] {
        std::fs::write(folder.0.join(name), "").unwrap();
    }
    assert_eq!(records.numbers().unwrap().len(), 3);
    assert_eq!(begin(&records).unwrap(), future + 2);
    assert!(records.claim(u64::MAX).unwrap());
    assert!(begin(&records).is_err());
}

#[test]
fn two_programs_at_once_never_share_a_record() {
    let folder = TestFolder::new("subeh");
    assert!(folder.records().claim(1 << 50).unwrap());
    let mut numbers: Vec<u64> = std::thread::scope(|scope| {
        let work = |thread: usize| {
            let records = Folder::new(folder.0.clone());
            let mut own = Vec::new();
            for _ in 0..40 {
                // všetky chcú to isté číslo
                let number = begin(&records).unwrap();
                let mut record = zora_core::record::Record::default();
                record.entries.push(zora_core::record::Entry {
                    setting: format!("{thread}-{number}"),
                    changes: vec![],
                });
                records.save(number, &record).unwrap();
                own.push((number, record));
            }
            for (number, record) in &own {
                assert_eq!(records.load(*number).unwrap(), *record);
            }
            own.into_iter()
                .map(|(number, _)| number)
                .collect::<Vec<_>>()
        };
        let threads: Vec<_> = (0..8).map(|n| scope.spawn(move || work(n))).collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect()
    });
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), 320);
}
