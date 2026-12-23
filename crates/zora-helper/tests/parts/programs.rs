//! Inštalácia programov: skrytá časť očami útočníka, ktorý ovládol okno, a celá cesta oboch častí.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use zora_core::programs::Day;
use zora_helper::programs::Ended;
use zora_helper::protocol::{MAX_REPLY, ProgramReport, Reply, Request, SetReport, receive, send};
use zora_helper::supply::{BESIDE, Downloads, Step};
use zora_helper::{Folder, Session};

use crate::store::{CODE, FIRST, NUMBER, SECOND, Server, Store, content, found, list};
use crate::support::{Computer, EDGE, TestFolder, Wire, catalog, choice, start_with};

const TIME: Duration = Duration::from_secs(5);

fn install(ids: &[&str]) -> Request {
    Request::Set(ids.iter().map(|id| choice(id, None)).collect())
}

/// Pošle žiadosť a na každú výzvu obsah, ktorý určí `sends`. Vráti výsledky a či časť skončila dobre.
fn exchange(
    store: &Store,
    request: &Request,
    sends: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> (Vec<Reply>, bool) {
    let folder = TestFolder::new(&format!("programy-{:?}", std::thread::current().id()));
    let (mut window, helper) = start_with(&Computer::default(), &folder.0, catalog(), store);
    let next = |window: &mut Wire| receive::<Reply>(window, TIME, MAX_REPLY);
    assert_eq!(next(&mut window).unwrap(), Reply::Ready);
    send(&mut window, TIME, request).unwrap();
    let mut replies = Vec::new();
    while let Ok(reply) = next(&mut window) {
        let content = match &reply {
            Reply::Content(id) => sends(id),
            _ => Some(Vec::new()),
        };
        replies.push(reply);
        let Some(content) = content else { break };
        if window.write_all(&content).is_err() {
            break;
        }
    }
    drop(window);
    (replies, helper.join().unwrap().is_ok())
}

fn right(id: &str) -> Option<Vec<u8>> {
    Some(content(id))
}

/// Výsledky programov v poradí, v akom prišli.
fn reports(replies: &[Reply]) -> Vec<(&str, &ProgramReport)> {
    let programs = replies.iter().filter_map(|reply| match reply {
        Reply::Program(result) => Some((result.program.as_str(), &result.report)),
        _ => None,
    });
    programs.collect()
}

fn failed(report: &ProgramReport, part: &str) -> bool {
    matches!(report, ProgramReport::Failed(reason) if reason.contains(part))
}

fn skipped(report: &ProgramReport, part: &str) -> bool {
    matches!(report, ProgramReport::Skipped(reason) if reason.contains(part))
}

const INSTALLED: ProgramReport = ProgramReport::Installed { restart: false };

#[test]
fn only_known_programs_are_accepted() {
    let text = Request::Set(vec![choice(FIRST, Some("/D=C:\\inde"))]);
    let store = Store::default();
    for request in [
        install(&["program.neznamy"]),
        install(&[FIRST, FIRST]),
        install(&[FIRST, "program.neznamy"]),
        install(&["Program.prvy"]),
        install(&["program."]),
        install(&[EDGE, "pocitac.program.prvy"]),
        text,
        Request::Uninstall(vec![]),
        Request::Uninstall(vec![FIRST.to_owned()]),
    ] {
        let (replies, ok) = exchange(&store, &request, &right);
        assert_eq!((replies, ok), (vec![], false), "{request:?}");
    }
    let state = store.state();
    assert!(state.questions.is_empty() && state.launched.is_empty());
}

#[test]
fn confirmed_programs_are_sent_checked_run_and_recorded() {
    let store = Store::default();
    let (replies, ok) = exchange(&store, &install(&[EDGE, FIRST, SECOND]), &right);
    assert!(ok, "{replies:?}");
    let [
        Reply::Record(_),
        Reply::Started(edge),
        Reply::Set(result),
        Reply::Confirming,
        Reply::Started(first),
        Reply::Content(wanted),
        Reply::Program(_),
        Reply::Started(_),
        Reply::Content(_),
        Reply::Program(_),
        Reply::Finished,
    ] = &replies[..]
    else {
        panic!("{replies:?}");
    };
    assert!([edge, first, wanted] == [EDGE, FIRST, FIRST]);
    assert!(matches!(result.report, SetReport::Changed(_)));
    assert_eq!(
        reports(&replies),
        [(FIRST, &INSTALLED), (SECOND, &INSTALLED)]
    );
    let state = store.state();
    assert_eq!(
        state.launched,
        [
            r#""SUBOR" /S /D=C:\Program Files\Prvy"#,
            r#""SYSTEM\msiexec.exe" /i "SUBOR" /qn /norestart REBOOT=ReallySuppress ALLUSERS=1 INSTALLDIR="C:\Program Files\Druhy""#,
        ]
    );
    assert_eq!(state.vaults, 0);
    let keys = [FIRST, SECOND].map(|id| state.added[id].entry.as_ref().unwrap().key.as_str());
    assert_eq!(keys, ["Prvy", CODE]);
    // Okienko vymenuje práve to, čo sa ide inštalovať.
    let [question] = &state.questions[..] else {
        panic!("{:?}", state.questions);
    };
    for part in ["Prvy 26.1 – Vydavateľ Prvy", "Druhy 26.1 – Vydavateľ Druhy"] {
        assert!(question.contains(part), "{question}");
    }
}

#[test]
fn without_a_yes_nothing_is_even_sent() {
    let store = Store::default();
    for (answer, part) in [
        (Ok(false), "nikto nepotvrdil"),
        (Err("bez obrazovky".to_owned()), "bez obrazovky"),
    ] {
        store.state().answer = answer;
        let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &right);
        let reports = reports(&replies);
        assert!(ok && reports.len() == 2, "{replies:?}");
        assert!(reports.iter().all(|(_, report)| skipped(report, part)));
        assert!(!replies.iter().any(|r| matches!(r, Reply::Content(_))));
    }
    let state = store.state();
    assert!(state.launched.is_empty() && state.added.is_empty() && state.vaults == 0);
}

#[test]
fn other_content_is_never_run_and_the_next_program_continues() {
    let changed = |at: usize| {
        move |id: &str| {
            let mut content = content(id);
            if id == FIRST {
                content[at] ^= 1;
            }
            Some(content)
        }
    };
    for at in [0, 65_535, 65_536, content(FIRST).len() - 1] {
        let store = Store::default();
        let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &changed(at));
        let reports = reports(&replies);
        assert!(ok && failed(reports[0].1, "nie je ten"), "{replies:?}");
        assert_eq!(reports[1], (SECOND, &INSTALLED));
        let state = store.state();
        assert!(state.launched.len() == 1 && state.launched[0].contains("/i"));
        assert!(!state.added.contains_key(FIRST) && state.vaults == 0);
    }
}

#[test]
fn shorter_content_ends_everything_and_longer_never_reaches_the_file() {
    for missing in [1, content(FIRST).len()] {
        let store = Store::default();
        let short = |id: &str| {
            let mut content = content(id);
            content.truncate(content.len() - missing);
            Some(content)
        };
        // Okno pošle menej a odíde.
        let folder = TestFolder::new(&format!("kratky-{missing}"));
        let (mut window, helper) = start_with(&Computer::default(), &folder.0, catalog(), &store);
        assert_eq!(
            receive::<Reply>(&mut window, TIME, MAX_REPLY).unwrap(),
            Reply::Ready
        );
        send(&mut window, TIME, &install(&[FIRST])).unwrap();
        while !matches!(
            receive(&mut window, TIME, MAX_REPLY).unwrap(),
            Reply::Content(_)
        ) {}
        window.write_all(&short(FIRST).unwrap()).unwrap();
        drop(window);
        assert!(helper.join().unwrap().is_err());
        let state = store.state();
        assert!(state.launched.is_empty() && state.added.is_empty() && state.vaults == 0);
    }
    // Bajt navyše posunie obsah ďalšieho programu, takže neprejde ani ten.
    let store = Store::default();
    let long = |id: &str| {
        let mut content = content(id);
        content.push(0);
        Some(content)
    };
    let (replies, _) = exchange(&store, &install(&[FIRST, SECOND]), &long);
    let reports = reports(&replies);
    assert_eq!(reports[0], (FIRST, &INSTALLED));
    assert!(failed(reports[1].1, "nie je ten"), "{replies:?}");
    assert_eq!(store.state().launched.len(), 1);
}

#[test]
fn old_list_and_a_wrong_clock_install_nothing() {
    let store = Store::default();
    let first_day = store.state().today.0;
    for (days, part) in [(121, "121 dňami"), (100_000, "novšiu ZORU")] {
        store.state().today = Day(first_day + days);
        let (replies, ok) = exchange(&store, &install(&[FIRST]), &right);
        assert!(ok && skipped(reports(&replies)[0].1, part), "{replies:?}");
    }
    store.state().today = Day(first_day - 2);
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert!(skipped(reports(&replies)[0].1, "hodiny"), "{replies:?}");
    assert!(store.state().questions.is_empty());
    store.state().today = Day(first_day + 120);
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert_eq!(reports(&replies), [(FIRST, &INSTALLED)]);
}

#[test]
fn present_program_and_foreign_folder_are_left_alone() {
    for version in ["26.1", "27.0", "25.9", "?"] {
        let store = Store::default();
        store.put("Prvy", version);
        let (replies, ok) = exchange(&store, &install(&[FIRST]), &right);
        let present = ProgramReport::Present(Some(version.to_owned()));
        assert!(ok);
        assert_eq!(reports(&replies), [(FIRST, &present)]);
        let state = store.state();
        assert!(state.questions.is_empty() && state.launched.is_empty() && state.added.is_empty());
    }
    let store = Store::default();
    store.state().folders.push("Prvy".to_owned());
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert!(
        skipped(reports(&replies)[0].1, "cudzie súbory"),
        "{replies:?}"
    );
    // Po vlastnej prerušenej inštalácii sa dá skúsiť znova.
    let started = list()[0].added(None);
    store.state().added.insert(FIRST.to_owned(), started);
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert_eq!(reports(&replies), [(FIRST, &INSTALLED)]);
}

#[test]
fn result_needs_both_the_code_and_the_program() {
    let run = |ended, version: Option<&str>| {
        let store = Store::default();
        store.state().ended = ended;
        store.state().version = version.map(ToOwned::to_owned);
        let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &right);
        assert!(ok);
        let reports = reports(&replies)
            .into_iter()
            .map(|(_, report)| report.clone());
        let reports: Vec<_> = reports.collect();
        (reports, store)
    };
    let (reports, store) = run(Ended::Code(0), None);
    assert!(failed(&reports[0], "program nie je"), "{reports:?}");
    assert!(store.state().added.is_empty());
    let (reports, store) = run(Ended::Code(0), Some("25.0"));
    assert!(failed(&reports[0], "iná verzia"), "{reports:?}");
    // Nainštalovala ho ZORA, takže ho musí vedieť aj odinštalovať.
    assert!(store.state().added[FIRST].entry.is_some());
    let (reports, _) = run(Ended::Code(1618), None);
    assert!(failed(&reports[1], "iná inštalácia"), "{reports:?}");
    let (reports, _) = run(Ended::Code(2), None);
    assert!(failed(&reports[0], "s chybou 2"), "{reports:?}");

    // Čo neskončilo, sa násilím neukončí, ďalšie sa nezačne a záznam o začatí ostane.
    let (reports, store) = run(Ended::Running, None);
    assert!(failed(&reports[0], "neukončila"), "{reports:?}");
    assert!(skipped(&reports[1], "ešte neskončila"), "{reports:?}");
    let state = store.state();
    assert_eq!(state.launched.len(), 1);
    assert_eq!(state.added[FIRST].entry, None);
}

#[test]
fn vanished_window_stops_only_the_next_program() {
    let store = Store::default();
    // Okno pošle obsah a hneď skončí.
    let folder = TestFolder::new("zmiznute");
    let (mut window, helper) = start_with(&Computer::default(), &folder.0, catalog(), &store);
    let _: Reply = receive(&mut window, TIME, MAX_REPLY).unwrap();
    send(&mut window, TIME, &install(&[FIRST, SECOND])).unwrap();
    while !matches!(
        receive(&mut window, TIME, MAX_REPLY).unwrap(),
        Reply::Content(_)
    ) {}
    window.write_all(&content(FIRST)).unwrap();
    drop(window);
    assert!(helper.join().unwrap().is_err());
    let state = store.state();
    assert_eq!((state.launched.len(), state.vaults), (1, 0));
    assert!(state.added[FIRST].entry.is_some() && !state.added.contains_key(SECOND));
}

#[test]
fn full_disk_and_another_zora_are_told() {
    let store = Store::default();
    store.state().broken_disk = true;
    let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &right);
    let all = reports(&replies);
    assert!(ok && all.len() == 2, "{replies:?}");
    assert!(all.iter().all(|(_, report)| failed(report, "plný")));
    store.state().broken_disk = false;
    store.state().busy = true;
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert!(skipped(reports(&replies)[0].1, "iná ZORA"), "{replies:?}");
    let state = store.state();
    assert!(state.launched.is_empty() && state.questions.len() == 1);
}

#[test]
fn only_own_programs_are_uninstalled_by_their_own_uninstaller() {
    let store = Store::default();
    exchange(&store, &install(&[FIRST, SECOND]), &right);
    store.put("Cudzi", "1.0");
    let uninstall = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        exchange(&store, &Request::Uninstall(ids), &right)
    };
    let clear = || {
        let mut state = store.state();
        state.launched.clear();
        state.questions.clear();
    };
    for wrong in [&["program.cudzi"][..], &[FIRST, FIRST], &[FIRST, ""]] {
        assert_eq!(uninstall(wrong), (vec![], false), "{wrong:?}");
    }
    clear();

    // Odinštalátor mimo priečinka programu sa nespustí, nech ho do zoznamu zapísal ktokoľvek.
    let before = store.state().installed[0].1.clone();
    for (location, part) in [
        (None, "program nenašla"),
        (Some(r"C:\Program Files\Prvy"), "nespustí"),
    ] {
        let mut wrong = found("Prvy", None, r"C:\Users\Public\uninstall.exe");
        wrong.location = location.map(ToOwned::to_owned);
        store.state().installed[0].1 = wrong;
        let (replies, _) = uninstall(&[FIRST]);
        assert!(failed(reports(&replies)[0].1, part), "{replies:?}");
        assert!(store.state().launched.is_empty() && store.state().added.len() == 2);
    }
    store.state().installed[0].1 = before;
    clear();

    store.state().answer = Ok(false);
    let (replies, _) = uninstall(&[FIRST]);
    assert!(skipped(reports(&replies)[0].1, "nepotvrdil"), "{replies:?}");
    store.state().answer = Ok(true);
    clear();

    let (replies, ok) = uninstall(&[FIRST, SECOND]);
    let removed = ProgramReport::Removed { restart: false };
    assert!(ok);
    assert_eq!(reports(&replies), [(FIRST, &removed), (SECOND, &removed)]);
    let state = store.state();
    assert_eq!(
        state.launched,
        [
            r#""C:\Program Files\Prvy\uninstall.exe" /S"#,
            r#""SYSTEM\msiexec.exe" /x {0A1B2C3D-0000-1111-2222-333344445555} /qn /norestart REBOOT=ReallySuppress"#,
        ]
    );
    assert!(state.questions[0].contains("Prvy\nDruhy") && state.added.is_empty());
    assert_eq!(state.installed.len(), 1);
}

#[test]
fn program_that_is_gone_or_stays_is_told() {
    let store = Store::default();
    exchange(&store, &install(&[FIRST, SECOND]), &right);
    let one = |id: &str| exchange(&store, &Request::Uninstall(vec![id.to_owned()]), &right).0;
    store.state().version = None;
    let replies = one(FIRST);
    assert!(failed(reports(&replies)[0].1, "ostal"), "{replies:?}");
    assert!(store.state().added.contains_key(FIRST));
    // Program odinštaloval človek sám.
    store.state().installed.clear();
    store.state().folders.clear();
    assert_eq!(reports(&one(FIRST)), [(FIRST, &ProgramReport::Gone)]);
    // Program sa medzitým aktualizoval a zapísal pod iným kľúčom.
    let path = r"C:\Program Files\Druhy\uninstall.exe";
    let moved = found("Druhy 27", Some("27.0"), path);
    store.state().installed.push(("Druhy 27".to_owned(), moved));
    let replies = one(SECOND);
    assert!(
        failed(reports(&replies)[0].1, "Windows Installer"),
        "{replies:?}"
    );
}

#[test]
fn the_same_program_elsewhere_belongs_to_the_person() {
    let uninstall = |store: &Store, id: &str| {
        let request = Request::Uninstall(vec![id.to_owned()]);
        let (replies, _) = exchange(store, &request, &right);
        reports(&replies)[0].1.clone()
    };
    // Program od ZORY človek odinštaloval a ten istý si nainštaloval sám inde: pod iným kľúčom, pod
    // tým istým a ako balík MSI.
    let elsewhere = r"C:\Inde\Prvy\uninstall.exe";
    let package = "{9A1B2C3D-0000-1111-2222-333344445555}";
    for own in [
        found("Prvy 64", Some("26.1"), elsewhere),
        found("Prvy", Some("26.1"), elsewhere),
        found(package, Some("26.1"), ""),
    ] {
        for files_left in [false, true] {
            let store = Store::default();
            exchange(&store, &install(&[FIRST]), &right);
            {
                let mut state = store.state();
                state.installed = vec![("Prvy".to_owned(), own.clone())];
                state.launched.clear();
                if !files_left {
                    state.folders.clear();
                }
            }
            let report = uninstall(&store, FIRST);
            let state = store.state();
            assert!(state.launched.is_empty(), "{own:?}: {:?}", state.launched);
            assert_eq!(state.installed.len(), 1);
            assert_eq!(report == ProgramReport::Gone, !files_left, "{report:?}");
            assert_eq!(state.added.contains_key(FIRST), files_left);
        }
    }
    // Program, ktorý sa sám aktualizoval pod nový kľúč, ale ostal vo svojom priečinku, je stále ten od
    // ZORY. Pri balíku MSI o priečinku hovorí iba zápis v zozname.
    let store = Store::default();
    exchange(&store, &install(&[FIRST, SECOND]), &right);
    let mut moved = found(package, Some("27.0"), "");
    moved.location = Some(r"C:\Program Files\Druhy\".to_owned());
    store.state().installed = vec![
        (
            "Prvy 27.0".to_owned(),
            found("Prvy 27", Some("27.0"), r"C:\Program Files\Prvy\un.exe"),
        ),
        ("Druhy".to_owned(), moved),
    ];
    for id in [FIRST, SECOND] {
        let removed = ProgramReport::Removed { restart: false };
        assert_eq!(uninstall(&store, id), removed, "{id}");
    }
}

#[test]
fn interrupted_installation_has_a_way_out() {
    let uninstall = |store: &Store| {
        let request = Request::Uninstall(vec![FIRST.to_owned()]);
        let (replies, _) = exchange(store, &request, &right);
        reports(&replies)[0].1.clone()
    };
    // Prerušila sa uprostred: súbory už sú, v zozname program ešte nie je.
    let store = Store::default();
    let started = list()[0].added(None);
    store.state().added.insert(FIRST.to_owned(), started);
    store.state().folders.push("Prvy".to_owned());
    let report = uninstall(&store);
    assert!(failed(&report, "nainštalovať znova"), "{report:?}");
    assert!(store.state().added.contains_key(FIRST), "záznam sa stratil");
    let (replies, _) = exchange(&store, &install(&[FIRST]), &right);
    assert_eq!(reports(&replies), [(FIRST, &INSTALLED)]);
    let removed = ProgramReport::Removed { restart: false };
    assert_eq!(uninstall(&store), removed);
    assert!(store.state().added.is_empty() && store.state().folders.is_empty());

    // Prerušila sa tesne pred koncom: program v zozname je, ZORA si to iba nestihla zapísať. Podľa
    // záznamu ho nájde aj taká, ktorá ho vo vlastnom zozname už nemá.
    exchange(&store, &install(&[FIRST]), &right);
    let started = list()[0].added(None);
    store.state().added.insert(FIRST.to_owned(), started);
    assert_eq!(uninstall(&store), removed);

    // Po začatej inštalácii neostalo nič.
    let started = list()[0].added(None);
    store.state().added.insert(FIRST.to_owned(), started);
    assert_eq!(uninstall(&store), ProgramReport::Gone);
    assert!(store.state().added.is_empty());
}

#[test]
fn older_list_installs_nothing_after_a_newer_one() {
    let store = Store::default();
    // Bez súhlasu si skrytá časť nezapamätá nič.
    store.state().answer = Ok(false);
    exchange(&store, &install(&[FIRST]), &right);
    assert_eq!(store.state().newest_list, Ok(0));
    store.state().answer = Ok(true);
    store.state().questions.clear();
    for (newest, part) in [
        (Ok(NUMBER + 1), "novšia ZORA"),
        (Err("nečitateľné".to_owned()), "nečitateľné"),
    ] {
        store.state().newest_list = newest;
        let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &right);
        let reports = reports(&replies);
        assert!(ok && reports.len() == 2, "{replies:?}");
        assert!(reports.iter().all(|(_, report)| skipped(report, part)));
    }
    assert!(store.state().questions.is_empty() && store.state().launched.is_empty());
    for (newest, id) in [(0, FIRST), (NUMBER, SECOND)] {
        store.state().newest_list = Ok(newest);
        let (replies, _) = exchange(&store, &install(&[id]), &right);
        assert_eq!(reports(&replies), [(id, &INSTALLED)]);
        assert_eq!(store.state().newest_list, Ok(NUMBER));
    }
    // Odinštalovať smie aj stará ZORA.
    store.state().newest_list = Ok(NUMBER + 1);
    let (replies, _) = exchange(&store, &Request::Uninstall(vec![FIRST.to_owned()]), &right);
    let removed = ProgramReport::Removed { restart: false };
    assert_eq!(reports(&replies), [(FIRST, &removed)]);
}

/// Celá cesta: okno pripraví súbory, spustí skrytú časť a dostane výsledky.
struct Bench {
    store: Store,
    server: Server,
    data: TestFolder,
    beside: TestFolder,
    shared: TestFolder,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self {
            store: Store::default(),
            server: Server::default(),
            data: TestFolder::new(&format!("{name}-data")),
            beside: TestFolder::new(&format!("{name}-vedla")),
            shared: TestFolder::new(&format!("{name}-pocitac")),
        }
    }

    /// Súbor v priečinku vedľa programu.
    fn put(&self, id: &str, content: &[u8]) {
        let folder = self.beside.0.join(BESIDE);
        fs::create_dir_all(&folder).unwrap();
        let program = list().into_iter().find(|program| program.id == id).unwrap();
        fs::write(folder.join(program.file_name()), content).unwrap();
    }

    fn run(&self, stop_at: Option<u32>) -> (BTreeMap<String, ProgramReport>, Vec<String>) {
        let (settings, programs) = (catalog(), list());
        let mut session = Session {
            catalog: &settings,
            system: Box::new(Computer::default()),
            account: Ok(Folder::new(self.data.0.clone())),
            computer: Box::new(self.shared.records()),
            helper: Box::new(|| {
                let (window, _) =
                    start_with(&Computer::default(), &self.shared.0, catalog(), &self.store);
                Ok(Box::new(window))
            }),
        };
        let shop = self.store.shop(&programs, &self.server);
        let downloads = Downloads::new(&self.data.0);
        let stop = AtomicBool::new(false);
        let mut steps = Vec::new();
        let mut done = BTreeMap::new();
        let chosen: Vec<_> = programs.iter().collect();
        let mut supply = |note: &mut dyn FnMut(&Reply)| {
            shop.prepare(
                &chosen,
                Some(&self.beside.0),
                &downloads,
                &stop,
                &mut |program, step| match step {
                    Step::Done(report) => {
                        let program = program.id.clone();
                        note(&Reply::Program(zora_helper::protocol::ProgramResult {
                            program,
                            report,
                        }));
                    }
                    Step::WrongFile => steps.push(format!("{} zlý", program.id)),
                    Step::Percent(percent) => {
                        steps.push(format!("{} {percent}", program.id));
                        if stop_at.is_some_and(|at| percent >= at) {
                            stop.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                },
            )
        };
        session.set(&[], &mut supply, &mut |reply| {
            if let Reply::Program(result) = reply {
                let before = done.insert(result.program.clone(), result.report.clone());
                assert_eq!(before, None, "{result:?} prišlo dvakrát");
            }
        });
        drop(downloads);
        assert!(!self.data.0.join("programy").exists());
        assert_eq!(done.len(), 2, "{done:?}");
        (done, steps)
    }
}

#[test]
fn window_uses_the_nearby_file_or_downloads_it() {
    let bench = Bench::new("priprava");
    bench.put(FIRST, &content(FIRST));
    bench.put(SECOND, b"podvrh");
    let (done, steps) = bench.run(None);
    assert!(done.values().all(|report| *report == INSTALLED), "{done:?}");
    assert_eq!(*bench.server.asked.lock().unwrap(), [SECOND]);
    let (zero, whole) = (format!("{SECOND} 0"), format!("{SECOND} 100"));
    assert_eq!(steps[..2], [format!("{SECOND} zlý"), zero]);
    assert_eq!(steps.last(), Some(&whole));

    // Druhý raz netreba nič: ani sťahovať, ani sa pýtať.
    let questions = bench.store.state().questions.len();
    let (done, _) = bench.run(None);
    let there = ProgramReport::Present(Some("26.1.0".to_owned()));
    assert!(done.values().all(|report| *report == there), "{done:?}");
    assert_eq!(bench.server.asked.lock().unwrap().len(), 1);
    assert_eq!(bench.store.state().questions.len(), questions);
}

#[test]
fn wrong_download_never_reaches_the_helper() {
    let mut bench = Bench::new("podvrh");
    let mut changed = content(FIRST);
    changed[9] ^= 1;
    let mut longer = content(SECOND);
    longer.push(0);
    bench.server.sends.insert(FIRST.to_owned(), changed);
    bench.server.sends.insert(SECOND.to_owned(), longer);
    let (done, _) = bench.run(None);
    assert!(
        done.values().all(|report| failed(report, "nie je ten")),
        "{done:?}"
    );
    assert!(bench.store.state().questions.is_empty());
}

#[test]
fn stopped_download_installs_nothing_more() {
    let bench = Bench::new("zrusene");
    let (done, _) = bench.run(Some(40));
    assert!(
        done.values().all(|report| skipped(report, "zrušil")),
        "{done:?}"
    );
    assert_eq!(bench.server.asked.lock().unwrap().len(), 1);
    assert!(bench.store.state().questions.is_empty());
}

#[test]
fn window_judges_like_the_helper_and_downloads_only_with_room() {
    // Cudzí priečinok okno spozná skôr, než niečo stiahne.
    let mut bench = Bench::new("priestor");
    bench.store.state().folders.push("Prvy".to_owned());
    let (done, _) = bench.run(None);
    assert!(skipped(&done[FIRST], "cudzie súbory"), "{done:?}");
    assert_eq!(*bench.server.asked.lock().unwrap(), [SECOND]);

    // Malému inštalátoru stačí málo miesta, celkom bez neho sa nezačne.
    for (free, enough) in [(150 << 20, false), (250 << 20, true)] {
        bench.server.free = Some(free);
        bench.store = Store::default();
        let (done, _) = bench.run(None);
        for report in done.values() {
            assert_eq!(*report == INSTALLED, enough, "{report:?}");
            assert_eq!(failed(report, "aspoň 201 MB"), !enough, "{report:?}");
        }
    }
}
