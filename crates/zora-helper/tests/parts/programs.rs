//! Inštalácia programov: skrytá časť očami útočníka, ktorý ovládol okno, a celá cesta oboch častí.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use zora_core::browsers::Browser;
use zora_core::catalog::Setting;
use zora_core::choice::choose;
use zora_core::programs::{Day, Program};
use zora_core::state::{Place, State};
use zora_helper::programs::Ended;
use zora_helper::protocol::{MAX_REPLY, ProgramReport, Reply, Request, SetReport, receive, send};
use zora_helper::supply::{BESIDE, Downloads, Source, Step};
use zora_helper::{Folder, Session};

use crate::store::{
    CHROME, CHROME_CODE, CODE, FIRST, NEWEST, NUMBER, SECOND, Server, Store, chrome, content,
    found, list, signed,
};
use crate::support::{Computer, EDGE, HOMEPAGE, TestFolder, Wire, catalog, choice, start_with};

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
    Some(framed(id, content(id)))
}

/// Obsah tak, ako ho posiela okno: bez pevnej dĺžky v zozname je pred ním jeho dĺžka.
fn framed(id: &str, content: Vec<u8>) -> Vec<u8> {
    let mut frame = Vec::new();
    if id == CHROME {
        frame.extend((content.len() as u64).to_le_bytes());
    }
    frame.extend(content);
    frame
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

fn installed(version: &str) -> ProgramReport {
    ProgramReport::Installed {
        version: version.to_owned(),
        restart: false,
    }
}

/// Oba obyčajné programy na skúšky majú rovnakú verziu.
static INSTALLED: LazyLock<ProgramReport> = LazyLock::new(|| installed("26.1"));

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
        [(FIRST, &*INSTALLED), (SECOND, &*INSTALLED)]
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
        assert_eq!(reports[1], (SECOND, &*INSTALLED));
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
    assert_eq!(reports[0], (FIRST, &*INSTALLED));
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
    assert_eq!(reports(&replies), [(FIRST, &*INSTALLED)]);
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
    assert_eq!(reports(&replies), [(FIRST, &*INSTALLED)]);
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
    assert_eq!(reports(&replies), [(FIRST, &*INSTALLED)]);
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
        assert_eq!(reports(&replies), [(id, &*INSTALLED)]);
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
    programs: Vec<Program>,
    store: Store,
    server: Server,
    data: TestFolder,
    beside: TestFolder,
    shared: TestFolder,
    computer: Computer,
    settings: Vec<Setting>,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self {
            programs: list(),
            store: Store::default(),
            server: Server::default(),
            data: TestFolder::new(&format!("{name}-data")),
            beside: TestFolder::new(&format!("{name}-vedla")),
            shared: TestFolder::new(&format!("{name}-pocitac")),
            computer: Computer::default(),
            settings: Vec::new(),
        }
    }

    /// Súbor v priečinku vedľa programu.
    fn put(&self, id: &str, content: &[u8]) {
        let folder = self.beside.0.join(BESIDE);
        fs::create_dir_all(&folder).unwrap();
        let mut programs = self.programs.iter();
        let program = programs.find(|program| program.id == id).unwrap();
        fs::write(folder.join(program.file_name()), content).unwrap();
    }

    fn run(&self, stop_at: Option<u32>) -> (BTreeMap<String, ProgramReport>, Vec<String>) {
        let (settings, programs) = (catalog(), &self.programs);
        let mut session = Session {
            catalog: &settings,
            system: Box::new(self.computer.clone()),
            account: Ok(Folder::new(self.data.0.clone())),
            computer: Box::new(self.shared.records()),
            helper: Box::new(|| {
                let (window, _) =
                    start_with(&self.computer, &self.shared.0, catalog(), &self.store);
                Ok(Box::new(window))
            }),
        };
        let shop = self.store.shop(programs, &self.server);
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
                    Step::WrongFile(_) => steps.push(format!("{} zlý", program.id)),
                    Step::Verified(version) => steps.push(format!("{} {version}", program.id)),
                    Step::Percent(percent) => {
                        steps.push(format!("{} {percent}", program.id));
                        if stop_at.is_some_and(|at| percent >= at) {
                            stop.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                },
            )
        };
        let settings: Vec<_> = self.settings.iter().collect();
        session.set(&settings, &mut supply, &mut |reply| {
            if let Reply::Program(result) = reply {
                let before = done.insert(result.program.clone(), result.report.clone());
                assert_eq!(before, None, "{result:?} prišlo dvakrát");
            }
        });
        drop(downloads);
        assert!(!self.data.0.join("programy").exists());
        assert_eq!(done.len(), programs.len(), "{done:?}");
        (done, steps)
    }
}

/// Chrome číta súbor so stránkou iba raz. Keď pribudne v tom istom behu, musí ho mať hneď po inštalácii,
/// aj keď je to v ostatných prehliadačoch už nastavené.
#[test]
fn homepage_waits_for_the_browser_from_the_same_run() {
    let mut bench = Bench::new("domov");
    let edge = Place::InitialPreferences(Browser::Edge);
    bench.computer.put(edge.clone(), State::File(None));
    let homepage = choice(HOMEPAGE, Some("https://example.com"));
    bench.settings = choose(&bench.computer, &catalog(), &[homepage]).unwrap();
    let programs = std::mem::take(&mut bench.programs);
    bench.run(None);
    assert!(matches!(
        bench.computer.get(&edge),
        Some(State::File(Some(_)))
    ));

    let before = bench.computer.write_count();
    bench.programs = programs;
    let chrome = Place::InitialPreferences(Browser::Chrome);
    let (computer, place) = (bench.computer.clone(), chrome.clone());
    bench.store.state().after = Some(Box::new(move || {
        let file = r#"{"distribution":{"msi":true}}"#.to_owned();
        computer.put(place.clone(), State::File(Some(file)));
    }));
    bench.run(None);
    let Some(State::File(Some(file))) = bench.computer.get(&chrome) else {
        panic!("súbor chýba");
    };
    assert!(file.contains("https://example.com") && file.contains("distribution"));

    // Zapísalo sa iba to, čo chýbalo, a beh má vlastný záznam na vrátenie.
    assert_eq!(bench.computer.write_count(), before + 1);
    assert_eq!(bench.shared.count(), 2);
}

#[test]
fn window_uses_the_nearby_file_or_downloads_it() {
    let bench = Bench::new("priprava");
    bench.put(FIRST, &content(FIRST));
    bench.put(SECOND, b"podvrh");
    let (done, steps) = bench.run(None);
    assert!(
        done.values().all(|report| *report == *INSTALLED),
        "{done:?}"
    );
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

    // Miesto sa počíta aj s tým, čo zaberú programy pripravené pred ním. Súbor vedľa programu na tom
    // nič nemení.
    for beside in [false, true] {
        if beside {
            bench.put(FIRST, &content(FIRST));
        }
        for (megabytes, first, second) in
            [(150, false, false), (208, true, false), (215, true, true)]
        {
            bench.server.free = Some(megabytes << 20);
            bench.store = Store::default();
            let (done, _) = bench.run(None);
            for (id, enough, needed) in [(FIRST, first, "207 MB"), (SECOND, second, "MB voľných")]
            {
                assert_eq!(done[id] == *INSTALLED, enough, "{megabytes}: {done:?}");
                assert_eq!(failed(&done[id], needed), !enough, "{megabytes}: {done:?}");
            }
        }
    }
}

/// Sieť vypadne uprostred: súbor je neúplný a server hlási chybu.
struct Broken(Server);

impl Source for Broken {
    fn download(
        &self,
        program: &Program,
        file: &mut File,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), String> {
        if program.id == FIRST {
            file.write_all(&content(FIRST)[..70_000]).unwrap();
            assert!(progress(70_000));
            return Err("server neodpovedá".to_owned());
        }
        // Po nedokončenom súbore neostalo na disku nič.
        let folder = self.0.asked.lock().unwrap().remove(0);
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
        self.0.download(program, file, progress)
    }

    fn hold(&self, path: &Path) -> io::Result<File> {
        self.0.hold(path)
    }

    fn sha256(&self, file: &mut File) -> io::Result<String> {
        self.0.sha256(file)
    }

    fn verify(&self, program: &Program, file: &File, path: &Path) -> Result<Program, String> {
        self.0.verify(program, file, path)
    }

    fn free_space(&self, folder: &Path) -> Option<u64> {
        self.0.free_space(folder)
    }
}

#[test]
fn broken_connection_leaves_the_other_programs() {
    let (store, programs) = (Store::default(), list());
    let data = TestFolder::new("vypadok");
    let server = Server::default();
    let folder = data.0.join("programy").display().to_string();
    server.asked.lock().unwrap().push(folder);
    let source = Broken(server);
    let shop = store.shop(&programs, &source);
    let downloads = Downloads::new(&data.0);
    let mut reports = Vec::new();
    let ready = shop.prepare(
        &programs.iter().collect::<Vec<_>>(),
        None,
        &downloads,
        &AtomicBool::new(false),
        &mut |_, step| {
            if let Step::Done(report) = step {
                reports.push(report);
            }
        },
    );
    assert!(failed(
        &reports[0],
        "nepodarilo stiahnuť: server neodpovedá"
    ));
    assert!(reports.len() == 1 && ready.len() == 1 && ready[0].program.id == SECOND);
}

#[test]
fn package_waits_until_the_account_has_no_computer_variables() {
    let names = vec!["ProgramData".to_owned(), "PUBLIC".to_owned()];
    // Hneď na začiatku sa o balíku nikto nepýta, ostatné programy sa nainštalujú. Keď sa premenná
    // objaví až po súhlase alebo po prenose, nespustí sa tiež.
    for (after, questions, sent) in [(0, 1, 1), (1, 1, 1), (2, 1, 2)] {
        let store = Store::default();
        store.state().overridden = (after, names.clone());
        let (replies, ok) = exchange(&store, &install(&[FIRST, SECOND]), &right);
        assert!(ok);
        let mut all = reports(&replies);
        all.sort_by_key(|(id, _)| *id == SECOND);
        assert_eq!(all[0], (FIRST, &*INSTALLED), "{replies:?}");
        for part in ["ProgramData, PUBLIC", "premenné prostredia"] {
            assert!(skipped(all[1].1, part), "{replies:?}");
        }
        let contents = replies.iter().filter(|r| matches!(r, Reply::Content(_)));
        assert_eq!(contents.count(), sent);
        let state = store.state();
        assert_eq!(state.questions.len(), questions);
        assert_eq!(state.questions[0].contains("Druhy"), after > 0);
        assert!(state.launched.len() == 1 && !state.added.contains_key(SECOND));
        assert_eq!(state.vaults, 0);
    }
    // Odinštalovanie balíka vykonáva tá istá služba. Program so svojím odinštalátorom to nezastaví.
    let store = Store::default();
    exchange(&store, &install(&[FIRST, SECOND]), &right);
    store.state().overridden = (0, names);
    store.state().launched.clear();
    let ids = [FIRST, SECOND].map(ToOwned::to_owned).to_vec();
    let (replies, _) = exchange(&store, &Request::Uninstall(ids), &right);
    let all = reports(&replies);
    assert_eq!(all[0].1, &ProgramReport::Removed { restart: false });
    assert!(failed(all[1].1, "ProgramData"), "{replies:?}");
    let state = store.state();
    assert!(state.launched.len() == 1 && state.added.contains_key(SECOND));
}

#[test]
fn newer_package_of_the_same_family_is_present() {
    let code = "{9A1B2C3D-0000-1111-2222-333344445555}";
    let family = |store: &Store, name: &str, version: &str| {
        let found = found(code, Some(version), "");
        let mut state = store.state();
        state.installed.push((name.to_owned(), found));
        state.related.push(code.to_owned());
    };
    // Názov s inou verziou by program neprezradil.
    let store = Store::default();
    family(&store, "Druhy balík 27", "27.0");
    let (replies, _) = exchange(&store, &install(&[SECOND]), &right);
    let present = ProgramReport::Present(Some("27.0".to_owned()));
    assert_eq!(reports(&replies), [(SECOND, &present)]);
    assert!(store.state().questions.is_empty());

    // Rodinu balíka vie v konte podvrhnúť hociktorý program. Do záznamu sa cudzí balík nedostane, ani
    // keď inštalácia zlyhá, preto ho ZORA nikdy neodinštaluje.
    for ended in [Ended::Code(1603), Ended::Code(0)] {
        let store = Store::default();
        let sends = |id: &str| {
            family(&store, "Cudzi", "9.0");
            right(id)
        };
        store.state().ended = ended;
        let (replies, _) = exchange(&store, &install(&[SECOND]), &sends);
        let good = ended == Ended::Code(0);
        assert_eq!(reports(&replies)[0].1 == &*INSTALLED, good, "{replies:?}");
        let state = store.state();
        let recorded = state
            .added
            .get(SECOND)
            .and_then(|added| added.entry.clone());
        let recorded = recorded.map(|entry| entry.key);
        assert_eq!(recorded.as_deref(), good.then_some(CODE));
    }
}

/// Obchod, v ktorom sa nainštaluje presne tá verzia, ktorá sa spustila.
fn as_listed() -> Store {
    let store = Store::default();
    store.state().version = Some(String::new());
    store
}

#[test]
fn signed_program_is_verified_before_the_question() {
    let store = as_listed();
    let (replies, ok) = exchange(&store, &install(&[CHROME, FIRST]), &right);
    assert!(ok, "{replies:?}");
    // Najprv sa overí súbor, až potom sa ZORA pýta. Druhý raz ho už nepýta.
    let [
        Reply::Content(wanted),
        Reply::Confirming,
        Reply::Started(chrome),
        Reply::Program(_),
        Reply::Started(_),
        Reply::Content(_),
        Reply::Program(_),
        Reply::Finished,
    ] = &replies[..]
    else {
        panic!("{replies:?}");
    };
    assert!([wanted, chrome] == [CHROME, CHROME]);
    let done = reports(&replies);
    assert_eq!(done, [(CHROME, &installed(NEWEST)), (FIRST, &*INSTALLED)]);
    let state = store.state();
    assert_eq!(
        state.launched[0],
        r#""SYSTEM\msiexec.exe" /i "SUBOR" /qn /norestart REBOOT=ReallySuppress ALLUSERS=1"#
    );
    // V okienku je skutočná verzia zo súboru a čím je tento program iný.
    let question = &state.questions[0];
    for part in [
        "Google Chrome 160.0.8200.2 – Google *\nPrvy 26.1 – Vydavateľ Prvy\n\n* ",
        "Nie je vopred vyskúšaný",
        "podpísal Google LLC",
        "aktualizovať sám",
    ] {
        assert!(question.contains(part), "{question}");
    }
    let added = &state.added[CHROME];
    assert_eq!(added.version, NEWEST);
    assert_eq!(added.entry.as_ref().unwrap().key, CHROME_CODE);
    assert_eq!(state.vaults, 0);
}

#[test]
fn signed_program_is_refused_for_every_wrong_thing() {
    let older = chrome().version.replace("159.", "158.");
    for (changes, part) in [
        (&[(0, "")][..], "nie je podpísaný"),
        (&[(0, "Google Inc")], "niekto iný"),
        (&[(1, "Iná firma")], "niekto iný"),
        (&[(2, "0011")], "certifikačná autorita"),
        (&[(3, "0011")], "pečiatky"),
        (&[(4, "kod")], "kód balíka"),
        (&[(5, CODE)], "nie je to Google Chrome"),
        (&[(6, "Google Chrome Beta")], "Google Chrome Beta"),
        (&[(7, "Google Inc")], "nie je to Google Chrome"),
        (&[(8, older.as_str())], "najmenej 159."),
        (&[(8, "160.0.8200.x")], "najmenej 159."),
        (&[(9, "Arm64;1033")], "procesora"),
        (&[(9, "")], "procesora"),
    ] {
        let store = Store::default();
        let sends = |id: &str| match id {
            CHROME => Some(framed(CHROME, signed(changes))),
            _ => right(id),
        };
        let (replies, ok) = exchange(&store, &install(&[CHROME, FIRST]), &sends);
        let done = reports(&replies);
        assert!(ok && failed(done[0].1, part), "{changes:?} {replies:?}");
        assert_eq!(done[1], (FIRST, &*INSTALLED));
        let state = store.state();
        assert!(!state.questions[0].contains("Chrome") && state.launched.len() == 1);
        assert!(!state.added.contains_key(CHROME) && state.vaults == 0);
        drop(state);
        // Keď iný program nie je, ZORA sa ani neopýta.
        let store = Store::default();
        let (_, ok) = exchange(&store, &install(&[CHROME]), &sends);
        assert!(ok && store.state().questions.is_empty());
    }
}

#[test]
fn signed_program_with_added_settings_is_refused() {
    // Podpis aj dĺžka súboru ostali, pribudol iba text medzi nulami na konci.
    let mut content = signed(&[]);
    let text = b"Gact2.0Omaha\0\x0Aetoken=abc";
    let end = content.len() - 4;
    content[end - text.len()..end].copy_from_slice(text);
    let store = Store::default();
    let sends = |_: &str| Some(framed(CHROME, content.clone()));
    let (replies, _) = exchange(&store, &install(&[CHROME]), &sends);
    let done = reports(&replies);
    assert!(failed(done[0].1, "vlastné nastavenia"), "{replies:?}");
    assert!(store.state().questions.is_empty() && store.state().launched.is_empty());
}

#[test]
fn signed_program_cannot_have_any_length() {
    let [least, most] = chrome().latest.unwrap().sizes;
    for size in [0, least - 1, most + 1, u64::MAX] {
        let store = Store::default();
        let sends = |_: &str| Some(size.to_le_bytes().to_vec());
        let (replies, ok) = exchange(&store, &install(&[CHROME]), &sends);
        assert!(!ok && replies.len() == 1, "{size}: {replies:?}");
        let state = store.state();
        assert!(state.questions.is_empty() && state.launched.is_empty() && state.vaults == 0);
    }
}

#[test]
fn signed_program_waits_for_a_yes_like_the_others() {
    let store = Store::default();
    store.state().answer = Ok(false);
    let (replies, ok) = exchange(&store, &install(&[CHROME]), &right);
    assert!(ok && skipped(reports(&replies)[0].1, "nepotvrdil"));
    store.state().answer = Ok(true);
    store.state().busy = true;
    let (replies, _) = exchange(&store, &install(&[CHROME]), &right);
    assert!(skipped(reports(&replies)[0].1, "iná ZORA"), "{replies:?}");
    assert!(!replies.iter().any(|r| matches!(r, Reply::Content(_))));
    let state = store.state();
    assert!(state.launched.is_empty() && state.added.is_empty() && state.vaults == 0);
}

#[test]
fn updated_signed_program_is_present_and_can_be_uninstalled() {
    let store = as_listed();
    let (replies, _) = exchange(&store, &install(&[CHROME]), &right);
    assert_eq!(reports(&replies), [(CHROME, &installed(NEWEST))]);
    // Aktualizoval sa sám: kód balíka ostal, verzia je iná.
    store.state().installed[0].1.version = Some("171.0.9000.9".to_owned());
    let (replies, _) = exchange(&store, &install(&[CHROME]), &right);
    let present = ProgramReport::Present(Some("171.0.9000.9".to_owned()));
    assert_eq!(reports(&replies), [(CHROME, &present)]);
    let uninstall = Request::Uninstall(vec![CHROME.to_owned()]);
    let (replies, _) = exchange(&store, &uninstall, &right);
    let removed = ProgramReport::Removed { restart: false };
    assert_eq!(reports(&replies), [(CHROME, &removed)]);
    let state = store.state();
    assert!(state.launched[1].contains(&format!("/x {CHROME_CODE}")));
    assert!(state.added.is_empty() && state.installed.is_empty());
}

#[test]
fn package_is_refused_when_the_account_has_its_own_record_of_it() {
    // Zápis o ktorejkoľvek verzii balíka stačí na odmietnutie ešte pred otázkou, zápis presne o tej
    // v súbore Chrome sa nájde, až keď ju ZORA pozná.
    let family = chrome().installed.upgrade_code.unwrap();
    for (id, code, asks) in [
        (SECOND, CODE, false),
        (CHROME, family.as_str(), false),
        (CHROME, CHROME_CODE, true),
    ] {
        let store = Store::default();
        store.state().in_account.push(code.to_owned());
        let (replies, ok) = exchange(&store, &install(&[id]), &right);
        assert!(
            ok && skipped(reports(&replies)[0].1, "vlastný zápis"),
            "{replies:?}"
        );
        let state = store.state();
        assert_eq!(state.questions.len(), usize::from(asks));
        assert!(state.launched.is_empty() && state.added.is_empty());
    }
    // Rovnako pri odinštalovaní.
    let store = Store::default();
    exchange(&store, &install(&[SECOND]), &right);
    store.state().in_account.push(CODE.to_owned());
    let uninstall = Request::Uninstall(vec![SECOND.to_owned()]);
    let (replies, _) = exchange(&store, &uninstall, &right);
    assert!(
        failed(reports(&replies)[0].1, "vlastný zápis"),
        "{replies:?}"
    );
    assert!(store.state().launched.len() == 1 && store.state().added.contains_key(SECOND));
}

#[test]
fn window_verifies_the_signed_program_too() {
    let mut bench = Bench::new("chrome");
    bench.programs = vec![chrome()];
    bench.store = as_listed();
    // Starší súbor vedľa programu sa nepoužije, stiahne sa nový.
    bench.put(CHROME, &signed(&[(8, "100.0.4000.1")]));
    let (done, steps) = bench.run(None);
    assert_eq!(done[CHROME], installed(NEWEST), "{done:?}");
    assert_eq!(*bench.server.asked.lock().unwrap(), [CHROME]);
    assert_eq!(steps[0], format!("{CHROME} zlý"));
    assert_eq!(steps.last(), Some(&format!("{CHROME} {NEWEST}")));

    // Dobrý sa použije, aj keď ho server už nemá.
    let mut bench = Bench::new("chrome-vedla");
    bench.programs = vec![chrome()];
    bench.store = as_listed();
    bench.put(CHROME, &signed(&[(8, "159.0.9000.1")]));
    let (done, _) = bench.run(None);
    assert_eq!(done[CHROME], installed("159.0.9000.1"), "{done:?}");
    assert!(bench.server.asked.lock().unwrap().is_empty());

    // Čo nemá správny podpis, sa k skrytej časti ani nedostane.
    let mut bench = Bench::new("chrome-podvrh");
    bench.programs = vec![chrome()];
    bench.store = as_listed();
    let wrong = signed(&[(2, "0011")]);
    bench.server.sends.insert(CHROME.to_owned(), wrong);
    let (done, _) = bench.run(None);
    assert!(failed(&done[CHROME], "certifikačná autorita"), "{done:?}");
    assert!(bench.store.state().questions.is_empty());
}
