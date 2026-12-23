//! Skúšky textového režimu na počítači v pamäti, ktorý pozná iba register. Skrytú časť nahrádza
//! vlákno; jej vlastné skúšky sú v `zora-helper`.

use std::fs;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use zora_core::catalog::{Edition, embedded};
use zora_core::drive::{Drive, Letter};
use zora_core::names::Name;
use zora_core::secret::Secret;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};
use zora_helper::{Folder, Helper, Link, Session, serve};

#[path = "../../zora-helper/tests/parts/store.rs"]
#[allow(dead_code)]
mod store;

use store::{FIRST, Server, Store, list, whole_list};

const EDGE: &str = "pocitac.edge-na-pozadi";

/// Kópie zdieľajú ten istý stav, rovnako ako okno a skrytá časť zdieľajú skutočný počítač.
#[derive(Clone, Default)]
struct Registry(Arc<Mutex<Content>>);

#[derive(Default)]
struct Content {
    values: Vec<(Place, State)>,
    writes: usize,
    /// Názov, ktorý platí do reštartu.
    active: Option<Name>,
}

impl Registry {
    fn writes(&self) -> usize {
        self.0.lock().unwrap().writes
    }

    fn values(&self) -> usize {
        self.0.lock().unwrap().values.len()
    }
}

impl System for Registry {
    fn windows(&self) -> Result<Windows, SystemError> {
        Ok(Windows {
            edition: Some(Edition::Pro),
            build: 26200,
        })
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        let content = self.0.lock().unwrap();
        let found = content.values.iter().find(|(p, _)| p == place);
        match place {
            Place::NetworkLogin(_) if found.is_none() => {
                return Ok(Reading::Found(State::NetworkLogin(None)));
            }
            Place::NetworkDrive(_) if found.is_none() => {
                return Ok(Reading::Found(State::NetworkDrive(None)));
            }
            _ => {}
        }
        if found.is_none() && !matches!(place, Place::Registry { .. }) {
            return Ok(Reading::Absent("nie je to tu".to_owned()));
        }
        Ok(Reading::Found(
            found.map_or(State::Registry(None), |(_, state)| state.clone()),
        ))
    }

    fn active_name(&self) -> Option<Name> {
        self.0.lock().unwrap().active.clone()
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        let mut content = self.0.lock().unwrap();
        content.writes += 1;
        content.values.retain(|(p, _)| p != place);
        if *state != State::Registry(None) {
            content.values.push((place.clone(), state.clone()));
        }
        Ok(())
    }
}

struct Wire(PipeReader, PipeWriter);

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.1.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link for Wire {
    fn limit(&mut self, _: Duration) {}
}

/// Prázdny priečinok na záznamy iba pre jednu skúšku.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("zora-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

fn start_helper(system: &Registry, folder: &Path) -> Box<dyn Link> {
    let (reader, other_writer) = io::pipe().unwrap();
    let (other_reader, writer) = io::pipe().unwrap();
    let (mut system, folder) = (system.clone(), folder.to_owned());
    let mut store = STORE.with(Clone::clone);
    thread::spawn(move || {
        let mut link = Wire(other_reader, other_writer);
        let helper = Helper {
            system: &mut system,
            catalog: &embedded().unwrap().settings,
            records: &Folder::new(folder),
            programs: whole_list(),
            workshop: &mut store,
        };
        serve(&mut link, helper)
    });
    Box::new(Wire(reader, writer))
}

fn run(system: &Registry, folder: &Path, args: &[&str]) -> Result<(bool, String), String> {
    run_with(system, folder, args, None)
}

thread_local! {
    /// Programy na tomto počítači.
    static STORE: Store = Store::default();
    /// Čo dostal počítač na pripojenie disku: údaje a dĺžku hesla.
    static CONNECTED: std::cell::RefCell<Option<(Registry, Drive, usize)>> = Default::default();
}

/// `typed` je heslo, ktoré človek napíše, keď sa ho program opýta.
fn run_with(
    system: &Registry,
    folder: &Path,
    args: &[&str],
    typed: Option<&str>,
) -> Result<(bool, String), String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let catalog = embedded().unwrap().settings;
    let mut session = Session {
        catalog: &catalog,
        system: Box::new(system.clone()),
        account: typed
            .map(|_| Folder::new(folder.join("konto")))
            .ok_or("záznamy konta táto skúška nemá".to_owned()),
        computer: Box::new(Folder::new(folder.to_owned())),
        helper: Box::new(|| Ok(start_helper(system, folder))),
    };
    let mut out = Vec::new();
    CONNECTED.with(|seen| {
        *seen.borrow_mut() = Some((system.clone(), example(), 0));
    });
    let mut network = zora_cli::Network {
        ask: &mut || Ok(Secret::new(typed.ok_or("na heslo sa nemal opýtať")?)?),
        connect: |drive, secret| {
            CONNECTED.with(|seen| {
                let mut seen = seen.borrow_mut();
                let (system, seen, length) = seen.as_mut().unwrap();
                (*seen, *length) = (drive, secret.units().len() - 1);
                Box::new(system.clone())
            })
        },
    };
    let (store, programs, server) = (STORE.with(Clone::clone), list(), Server::default());
    let goods = zora_cli::Goods {
        shop: store.shop(&programs, &server),
        beside: None,
        data: Ok(folder.join("data")),
    };
    let ok = zora_cli::run(&args, &mut session, &mut network, &goods, &mut out)?;
    Ok((ok, String::from_utf8(out).unwrap()))
}

#[test]
fn nothing_changes_without_the_switch() {
    let folder = folder("bez-prepinaca");
    let system = Registry::default();
    for args in [&[][..], &["ukaz"], &["ukaz", EDGE], &["nastav", EDGE]] {
        let (ok, text) = run(&system, &folder, args).unwrap();
        assert!(ok);
        assert!(
            text.contains("Edge na pozadí: rozhoduje nastavenie Edge → vypnuté"),
            "{text}"
        );
    }
    assert_eq!(system.writes(), 0);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn change_is_recorded_and_can_be_undone() {
    let folder = folder("vratenie");
    let system = Registry::default();
    let (ok, text) = run(&system, &folder, &["nastav", EDGE, "--naozaj"]).unwrap();
    assert!(ok && text.contains("zmenené a overené"), "{text}");
    assert_eq!(system.values(), 2);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    let (_, again) = run(&system, &folder, &["nastav", EDGE, "--naozaj"]).unwrap();
    assert!(again.contains("už bolo nastavené"), "{again}");

    let writes = system.writes();
    let (_, text) = run(&system, &folder, &["vrat"]).unwrap();
    assert!(
        text.contains("spúšťanie Edge vopred: vypnuté → rozhoduje nastavenie Edge"),
        "{text}"
    );
    assert_eq!(system.writes(), writes);

    let (_, text) = run(&system, &folder, &["vrat", "--naozaj"]).unwrap();
    assert!(text.contains("vrátené a overené"), "{text}");
    assert_eq!(system.values(), 0);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn text_follows_the_setting_after_an_equals_sign() {
    let folder = folder("texty");
    let mut system = Registry::default();
    let named = |name: &str| State::Name(Name(name.to_owned()));
    system
        .write(&Place::Workgroup, &named("WORKGROUP"))
        .unwrap();
    system.write(&Place::ComputerName, &named("STARY")).unwrap();
    system.0.lock().unwrap().active = Some(Name("STARY".to_owned()));

    let (group, name) = ("pocitac.skupina=SKUPINA", "pocitac.nazov=PC-01");
    let (_, text) = run(&system, &folder, &["ukaz", "pocitac.skupina"]).unwrap();
    assert!(text.contains("pracovná skupina: WORKGROUP"), "{text}");
    let (_, text) = run(&system, &folder, &["ukaz", group]).unwrap();
    assert!(
        text.contains("pracovná skupina: WORKGROUP → SKUPINA"),
        "{text}"
    );
    for wrong in [
        "pocitac.skupina",
        "pocitac.skupina=",
        "pocitac.skupina=A=B",
        "pocitac.skupina=stary",
        "pocitac.nazov=PC 01",
        "pocitac.edge-na-pozadi=1",
    ] {
        assert!(
            run(&system, &folder, &["nastav", wrong, "--naozaj"]).is_err(),
            "{wrong}"
        );
    }
    assert_eq!(system.writes(), 2);

    let (ok, text) = run(&system, &folder, &["nastav", group, name, "--naozaj"]).unwrap();
    assert!(
        ok && text.contains("názov počítača: STARY → PC-01"),
        "{text}"
    );
    assert!(
        text.contains("čaká na reštart, zatiaľ platí STARY"),
        "{text}"
    );
    let (_, text) = run(&system, &folder, &["nastav", group, name, "--naozaj"]).unwrap();
    assert!(text.contains("vracať netreba nič"), "{text}");
    let (_, text) = run(&system, &folder, &["vrat", "--naozaj"]).unwrap();
    assert!(text.contains("SKUPINA → WORKGROUP"), "{text}");
    assert!(text.contains("PC-01 → STARY"), "{text}");
    fs::remove_dir_all(folder).unwrap();
}

fn example() -> Drive {
    Drive {
        letter: Letter::try_from('Z').unwrap(),
        path: r"\\server\adresar".to_owned().try_into().unwrap(),
        user: Some("meno".to_owned().try_into().unwrap()),
        password: zora_core::drive::Password::Typed,
    }
}

#[test]
fn password_is_asked_for_and_never_an_argument() {
    let folder = folder("disk");
    fs::create_dir(folder.join("konto")).unwrap();
    let system = Registry::default();
    let share = |letter: &str| format!(r"konto.sietovy-disk={letter}\\server\adresar");
    let (drive, user) = (share("Z:"), "--meno=meno");
    let drive = drive.as_str();
    let connected = || CONNECTED.with(|seen| seen.borrow_mut().take().unwrap());

    // Ukázať sa dá bez hesla.
    for command in ["ukaz", "nastav"] {
        let (_, text) = run(&system, &folder, &[command, drive, user]).unwrap();
        assert!(
            text.contains(r"disk Z: nepripojený → \\server\adresar"),
            "{text}"
        );
    }
    for wrong in [
        &["nastav", "konto.sietovy-disk", "--naozaj"][..],
        &["nastav", r"konto.sietovy-disk=\\server\adresar", "--naozaj"],
        &["nastav", &share("C:"), "--naozaj"],
        &["nastav", drive, user, "--heslo=x", "--naozaj"],
    ] {
        assert!(
            run_with(&system, &folder, wrong, Some("x")).is_err(),
            "{wrong:?}"
        );
    }
    assert_eq!(system.writes(), 0);

    let args = ["nastav", drive, user, "--naozaj"];
    let (ok, text) = run_with(&system, &folder, &args, Some("tajne-77")).unwrap();
    assert!(ok && !text.contains("tajne-77"), "{text}");
    let (_, seen, length) = connected();
    assert_eq!((seen, length), (example(), 8));
    assert_eq!(system.writes(), 2);
    let (ok, _) = run_with(&system, &folder, &["vrat", "--naozaj"], Some("")).unwrap();
    assert!(ok);

    // Prázdne heslo je výslovná voľba, bez mena sa naň ani nepýta.
    run_with(&system, &folder, &args, Some("")).unwrap();
    let (_, seen, length) = connected();
    assert!(seen.note().unwrap().contains("Bez hesla") && length == 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn run_that_cannot_be_returned_is_closed_by_its_own_command() {
    let folder = folder("uzavretie");
    let system = Registry::default();
    run(&system, &folder, &["nastav", EDGE, "--naozaj"]).unwrap();
    let file = fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
    let text = fs::read_to_string(file.path()).unwrap();
    fs::write(file.path(), text.replace(EDGE, "pocitac.zrusena")).unwrap();
    let (ok, text) = run(&system, &folder, &["vrat", "--naozaj"]).unwrap();
    assert!(!ok && text.contains("príkaz „uzavri“"), "{text}");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    let (ok, text) = run(&system, &folder, &["uzavri", "--naozaj"]).unwrap();
    assert!(!ok && text.contains("odmietnuté: "), "{text}");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn mistakes_change_nothing() {
    let folder = folder("omyly");
    let system = Registry::default();
    for args in [
        &["nastav", "--naozaj"][..],
        &["nastav", EDGE, "pocitac.vymyslene", "--naozaj"],
        &["nastav", EDGE, "--naozja"],
        &["ukaz", "--naozaj"],
        &["vrat", "zaznam.json", "--naozaj"],
        &["vymaz"],
        &["uzavri"],
    ] {
        assert!(run(&system, &folder, args).is_err(), "{args:?}");
    }
    assert_eq!(system.writes(), 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn program_is_shown_installed_and_uninstalled() {
    let folder = folder("programy");
    let system = Registry::default();
    let run = |args: &[&str]| run(&system, &folder, args).unwrap();
    let (ok, text) = run(&["nastav", FIRST]);
    assert!(ok && text.contains("nainštaluje sa, 0,2 MB"), "{text}");
    let (ok, text) = run(&["nastav", EDGE, FIRST, "--naozaj"]);
    assert!(ok && text.contains("nainštalovaný a overený"), "{text}");
    assert!(text.contains("zmenené a overené"), "{text}");
    let (_, text) = run(&["ukaz", FIRST]);
    assert!(text.contains("v počítači je verzia 26.1.0"), "{text}");
    let (_, text) = run(&["odinstaluj"]);
    assert!(
        text.contains("Prvy 26.1") && text.contains("Nič sa nezmenilo"),
        "{text}"
    );
    // Vrátenie nastavení sa programov netýka.
    run(&["vrat", "--naozaj"]);
    STORE.with(|store| assert_eq!(store.state().installed.len(), 1));
    let (ok, text) = run(&["odinstaluj", "--naozaj"]);
    assert!(ok && text.contains("odinštalovaný"), "{text}");
    STORE.with(|store| assert!(store.state().installed.is_empty()));
    fs::remove_dir_all(folder).unwrap();
}
