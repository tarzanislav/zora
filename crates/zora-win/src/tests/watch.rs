//! Čo číta Dohľad, na skutočnom Windows. Nemení sa pritom nič, iba do denníka Application pribudne pár
//! skúšobných udalostí.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use zora_core::catalog::{Hive, ServiceStart};
use zora_core::system::SystemError;

use crate::watch::{self, Open, Place};

#[test]
fn services_and_programs_are_the_same_as_windows_tools_say() {
    let services = watch::services().unwrap();
    let find = |name: &str| {
        let mut own = services.iter();
        own.find(|service| service.name.eq_ignore_ascii_case(name))
    };
    let log = find("EventLog").unwrap();
    assert!(
        log.running && log.start == Some(ServiceStart::Automatic),
        "{log:?}"
    );
    // Kópie služieb konta majú príponu prihlásenia, tá sa odreže.
    let list = super::powershell(&["-Command", "(Get-Service).Name"]);
    let is_copy = |line: &str, name: &str| {
        let end = line.rsplit_once('_');
        end.is_some_and(|(start, _)| start.eq_ignore_ascii_case(name))
    };
    let known = |name: &str| {
        list.lines()
            .map(str::trim)
            .any(|line| line.eq_ignore_ascii_case(name) || is_copy(line, name))
    };
    let unknown = services.iter().filter(|service| !known(&service.name));
    let unknown: Vec<&str> = unknown.map(|service| service.name.as_str()).collect();
    assert!(services.len() > 100 && unknown.len() < 5, "{unknown:?}");

    let programs = watch::installed().unwrap();
    assert!(programs.iter().all(|program| !program.name.is_empty()));
    assert!(!programs.is_empty());
}

#[test]
fn logs_of_windows_are_read_from_the_newest_and_a_missing_one_is_told() {
    let all = watch::history("System", "*", 20, |_| true).unwrap();
    assert_eq!(all.len(), 20);
    assert!(
        all.iter()
            .all(|xml| xml.starts_with("<Event ") && xml.contains("<EventRecordID>"))
    );
    let asked = std::cell::Cell::new(0);
    let some = watch::history("System", "*", 20, |_| {
        asked.set(asked.get() + 1);
        false
    });
    assert_eq!((some, asked.get()), (Ok(Vec::new()), 1));

    let missing = "Zora-Taky-Dennik-Nie-Je/Operational";
    let expected = SystemError::Other("v tomto Windows nie je".to_owned());
    assert_eq!(
        watch::history(missing, "*", 1, |_| true),
        Err(expected.clone())
    );
    assert_eq!(watch::subscribe(missing, "*").unwrap_err(), expected);
    let mut subscription = watch::subscribe("System", "*[System[(Level=1)]]").unwrap();
    assert_eq!(subscription.take(10), Ok(Vec::new()));
}

/// Udalosti prídu počas behu, a hoci ich je menej, než sa naraz berie, žiadna sa nestratí.
#[test]
fn new_events_arrive_while_the_program_runs() {
    let question = "*[System[Provider[@Name='Application'] and (EventID=917)]]";
    let mut subscription = watch::subscribe("Application", question).unwrap();
    assert_eq!(subscription.take(100), Ok(Vec::new()));
    for round in 0..2 {
        let write = "1..3 | ForEach-Object { [Diagnostics.EventLog]::WriteEntry('Application', \
                     'skuska', 'Information', 917) }";
        super::powershell(&["-Command", write]);
        let mut all = Vec::new();
        for _ in 0..50 {
            all.extend(subscription.take(100).unwrap());
            if all.len() >= 3 {
                break;
            }
            sleep(Duration::from_millis(100));
        }
        // Nech je pri chybe jasné, či nepracuje odber, alebo udalosti vôbec nevznikli.
        let written = watch::history("Application", question, 10, |_| true).map(|all| all.len());
        assert_eq!(
            all.len(),
            3,
            "{round}. kolo, v denníku je {written:?}: {all:?}"
        );
        assert_eq!(subscription.take(100), Ok(Vec::new()));
    }
}

#[test]
fn process_is_followed_to_its_end() {
    // Bez okna; čaká na vstup, ktorý nikdy nepríde.
    let mut child = Command::new(r"C:\Windows\System32\cmd.exe")
        .args(["/c", "set /p x= & exit 7"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .unwrap();
    let find = || {
        let mut all = watch::processes().unwrap().into_iter();
        all.find(|process| process.id == child.id())
    };
    let own = find().unwrap();
    assert_eq!(
        (own.parent, own.name.as_str()),
        (std::process::id(), "cmd.exe")
    );
    let open = Open::new(own.id).unwrap();
    assert_eq!(open.code(), None);
    assert!(open.is_elevated().is_some());
    assert!(open.file().unwrap().ends_with("cmd.exe"));
    let usage = open.usage().unwrap();
    let me = Open::new(std::process::id()).unwrap().usage().unwrap();
    assert!(
        usage.memory > 100_000 && usage.started >= me.started && usage.ended == 0,
        "{usage:?}"
    );
    assert_eq!(watch::responds(own.id, Duration::from_millis(100)), None);

    drop(child.stdin.take());
    child.wait().unwrap();
    sleep(Duration::from_millis(100));
    assert!(open.code().is_some());
    // Aj kým ho niekto drží otvorený, medzi bežiacimi už nie je.
    assert!(
        !watch::processes()
            .unwrap()
            .iter()
            .any(|process| process.id == own.id)
    );
}

#[test]
fn registry_is_described_without_its_content() {
    let root = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let (values, all) = watch::values(Hive::LocalMachine, root, 10).unwrap();
    assert_eq!((values.len(), all), (10, false));
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon";
    let (values, _) = watch::values(Hive::LocalMachine, key, 1000).unwrap();
    let shell = values
        .iter()
        .find(|value| value.key.is_empty() && value.name == "Shell");
    // „explorer.exe“ a ukončovacia nula, po dva bajty
    assert_eq!(
        shell.map(|shell| (shell.kind, shell.size)),
        Some(("REG_SZ", 26))
    );
    let missing = watch::values(Hive::LocalMachine, r"SOFTWARE\ZoraNieJe", 10);
    assert_eq!(missing, Ok((Vec::new(), true)));
    assert_eq!(
        watch::subkeys(Hive::CurrentUser, "ZoraNieJe"),
        Ok(Vec::new())
    );
}

#[test]
fn small_facts_are_known() {
    let tasks = watch::tasks().unwrap();
    assert!(tasks.len() > 20 && tasks.iter().all(|task| task.path.starts_with('\\')));
    assert!(watch::power_plan().is_some_and(|plan| plan.len() == 36));
    assert!(watch::windows_disk().is_some_and(|free| free > 0));
    let load = watch::load().unwrap();
    assert!(load.total >= load.idle && load.free_memory > 0, "{load:?}");
    let own = std::env::var("USERNAME").unwrap();
    let folders = watch::account_folders();
    assert!(
        folders
            .iter()
            .any(|folder| folder.eq_ignore_ascii_case(&own))
    );
    assert_eq!(watch::zone(&std::env::current_exe().unwrap()), None);
}

#[test]
fn there_is_only_one_watch() {
    let first = Place::take(Duration::ZERO).unwrap();
    assert!(first.is_some());
    // To isté vlákno by svoj zámok dostalo aj druhýkrát.
    let second = || Place::take(Duration::from_millis(50)).unwrap().is_some();
    assert!(!std::thread::spawn(second).join().unwrap());
    drop(first);
    assert!(std::thread::spawn(second).join().unwrap());
}
