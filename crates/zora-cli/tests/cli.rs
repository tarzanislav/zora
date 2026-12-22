//! Skúšky textového režimu na počítači v pamäti, ktorý pozná iba register. Skrytú časť nahrádza
//! vlákno; jej vlastné skúšky sú v `zora-helper`.

use std::fs::{self, File};
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use zora_core::catalog::{Edition, embedded};
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};
use zora_helper::{Link, Session, Store, serve};

const EDGE: &str = "pocitac.edge-na-pozadi";

/// Kópie zdieľajú ten istý stav, rovnako ako okno a skrytá časť zdieľajú skutočný počítač.
#[derive(Clone, Default)]
struct Registry(Arc<Mutex<Content>>);

#[derive(Default)]
struct Content {
    values: Vec<(Place, State)>,
    writes: usize,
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
        if !matches!(place, Place::Registry { .. }) {
            return Ok(Reading::Absent("nie je to tu".to_owned()));
        }
        let content = self.0.lock().unwrap();
        let found = content.values.iter().find(|(p, _)| p == place);
        Ok(Reading::Found(
            found.map_or(State::Registry(None), |(_, state)| state.clone()),
        ))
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

fn store(folder: &Path) -> Store {
    let open = |path: &Path| File::open(path).map_err(|error| error.to_string());
    Store::new(folder.to_owned(), None, open)
}

fn start_helper(system: &Registry, folder: &Path) -> Box<dyn Link> {
    let (reader, other_writer) = io::pipe().unwrap();
    let (other_reader, writer) = io::pipe().unwrap();
    let (mut system, folder) = (system.clone(), folder.to_owned());
    thread::spawn(move || {
        let mut link = Wire(other_reader, other_writer);
        let store = || Ok(store(&folder));
        serve(&mut link, &mut system, &embedded().unwrap(), &store)
    });
    Box::new(Wire(reader, writer))
}

fn run(system: &Registry, folder: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let catalog = embedded().unwrap();
    let mut session = Session {
        catalog: &catalog,
        system: Box::new(system.clone()),
        account: Err("záznamy konta táto skúška nemá".to_owned()),
        computer: Box::new(|| Ok(Some(store(folder)))),
        helper: Box::new(|| Ok(start_helper(system, folder))),
    };
    let mut out = Vec::new();
    let ok = zora_cli::run(&args, &mut session, &mut out)?;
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
            text.contains("BackgroundModeEnabled: nenastavené → 0"),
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
        text.contains("StartupBoostEnabled: 0 → nenastavené"),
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
    ] {
        assert!(run(&system, &folder, args).is_err(), "{args:?}");
    }
    assert_eq!(system.writes(), 0);
    fs::remove_dir_all(folder).unwrap();
}
