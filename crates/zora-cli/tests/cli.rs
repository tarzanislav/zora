//! Skúšky textového režimu na počítači v pamäti, ktorý pozná iba register.

use std::fs;
use std::path::{Path, PathBuf};

use zora_core::catalog::Edition;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

const EDGE: &str = "pocitac.edge-na-pozadi";

#[derive(Default)]
struct Registry {
    values: Vec<(Place, State)>,
    writes: usize,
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
        let found = self.values.iter().find(|(p, _)| p == place);
        Ok(Reading::Found(
            found.map_or(State::Registry(None), |(_, state)| state.clone()),
        ))
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.writes += 1;
        self.values.retain(|(p, _)| p != place);
        if *state != State::Registry(None) {
            self.values.push((place.clone(), state.clone()));
        }
        Ok(())
    }
}

/// Prázdny priečinok na záznamy iba pre jednu skúšku.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("zora-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

fn run(system: &mut Registry, folder: &Path, args: &[&str]) -> Result<(bool, String), String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let mut out = Vec::new();
    let ok = zora_cli::run(&args, system, folder, &mut out)?;
    Ok((ok, String::from_utf8(out).unwrap()))
}

#[test]
fn nothing_changes_without_the_switch() {
    let folder = folder("bez-prepinaca");
    let mut system = Registry::default();
    for args in [&[][..], &["ukaz"], &["ukaz", EDGE], &["nastav", EDGE]] {
        let (ok, text) = run(&mut system, &folder, args).unwrap();
        assert!(ok);
        assert!(
            text.contains("BackgroundModeEnabled: nenastavené → 0"),
            "{text}"
        );
    }
    assert_eq!(system.writes, 0);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn change_is_recorded_and_can_be_undone() {
    let folder = folder("vratenie");
    let mut system = Registry::default();
    let (ok, text) = run(&mut system, &folder, &["nastav", EDGE, "--naozaj"]).unwrap();
    assert!(ok && text.contains("zmenené a overené"), "{text}");
    assert_eq!(system.values.len(), 2);

    let files: Vec<_> = fs::read_dir(&folder).unwrap().map(|f| f.unwrap()).collect();
    assert_eq!(files.len(), 1);
    let file = files[0].path();
    let file = file.to_str().unwrap();
    assert!(text.contains(file), "{text}");

    let (_, again) = run(&mut system, &folder, &["nastav", EDGE, "--naozaj"]).unwrap();
    assert!(again.contains("už bolo nastavené"), "{again}");

    let writes = system.writes;
    let (_, text) = run(&mut system, &folder, &["vrat", file]).unwrap();
    assert!(
        text.contains("StartupBoostEnabled: 0 → nenastavené"),
        "{text}"
    );
    assert_eq!(system.writes, writes);

    let (ok, _) = run(&mut system, &folder, &["vrat", file, "--naozaj"]).unwrap();
    assert!(ok);
    assert!(system.values.is_empty());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn mistakes_change_nothing() {
    let folder = folder("omyly");
    let mut system = Registry::default();
    for args in [
        &["nastav", "--naozaj"][..],
        &["nastav", EDGE, "pocitac.vymyslene", "--naozaj"],
        &["nastav", EDGE, "--naozja"],
        &["ukaz", "--naozaj"],
        &["vrat", "chyba.json", "--naozaj"],
        &["vymaz"],
    ] {
        assert!(run(&mut system, &folder, args).is_err(), "{args:?}");
    }
    assert_eq!(system.writes, 0);
    fs::remove_dir_all(folder).unwrap();
}
