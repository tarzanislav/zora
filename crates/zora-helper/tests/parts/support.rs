//! Počítač v pamäti a spojenie bez Windows.

use std::fs;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use zora_core::catalog::{Edition, Setting, embedded};
use zora_core::choice::Choice;
use zora_core::names::Name;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};
use zora_helper::{Folder, Link};

/// Voľby počítača, ktoré menia iba register.
pub const EDGE: &str = "pocitac.edge-na-pozadi";
pub const HELP: &str = "pocitac.pomoc-na-dialku";
pub const PLAY: &str = "pocitac.automaticke-prehravanie";
/// Voľby, ktoré si pýtajú text.
pub const GROUP: &str = "pocitac.skupina";
pub const NAME: &str = "pocitac.nazov";
/// Voľba konta, ktorá pripája sieťový disk.
pub const DRIVE: &str = "konto.sietovy-disk";
/// Voľba konta.
pub const EXTENSIONS: &str = "konto.pripony-suborov";

pub fn catalog() -> Vec<Setting> {
    embedded().unwrap().settings
}

/// Voľba bez textu alebo s ním.
pub fn choice(id: &str, text: Option<&str>) -> Choice {
    Choice {
        id: id.to_owned(),
        text: text.map(ToOwned::to_owned),
    }
}

pub fn named(name: &str) -> State {
    State::Name(Name(name.to_owned()))
}

/// Počítač, ktorý pozná register a voľby Prieskumníka. Názvy má, iba keď sa mu dajú. Kópie zdieľajú ten istý stav, rovnako ako
/// okno a skrytá časť zdieľajú skutočný počítač.
#[derive(Clone, Default)]
pub struct Computer {
    values: Arc<Mutex<Vec<(Place, State)>>>,
    pub writes: Arc<Mutex<Vec<Place>>>,
    /// Názov, ktorý platí do reštartu.
    active: Option<Name>,
}

impl Computer {
    /// Počítač s názvom a skupinou, na ktorom sa ešte nič nezmenilo.
    pub fn with_names(name: &str, group: &str) -> Self {
        let computer = Self {
            active: Some(Name(name.to_owned())),
            ..Self::default()
        };
        computer.put(Place::ComputerName, named(name));
        computer.put(Place::Workgroup, named(group));
        computer
    }

    /// Zmena, ktorú neurobila ZORA.
    pub fn put(&self, place: Place, state: State) {
        let mut values = self.values.lock().unwrap();
        values.retain(|(p, _)| *p != place);
        values.push((place, state));
    }

    pub fn get(&self, place: &Place) -> Option<State> {
        let values = self.values.lock().unwrap();
        let found = values.iter().find(|(p, _)| p == place);
        found.map(|(_, state)| state.clone())
    }

    pub fn values(&self) -> Vec<(Place, State)> {
        self.values.lock().unwrap().clone()
    }

    pub fn write_count(&self) -> usize {
        self.writes.lock().unwrap().len()
    }
}

impl System for Computer {
    fn windows(&self) -> Result<Windows, SystemError> {
        Ok(Windows {
            edition: Some(Edition::Pro),
            build: 26200,
        })
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        let values = self.values.lock().unwrap();
        let found = values.iter().find(|(p, _)| p == place);
        Ok(match (found, place) {
            (Some((_, state)), _) => Reading::Found(state.clone()),
            (None, Place::Registry { .. }) => Reading::Found(State::Registry(None)),
            (None, Place::Explorer(_)) => Reading::Found(State::Switch(false)),
            (None, Place::NetworkLogin(_)) => Reading::Found(State::NetworkLogin(None)),
            (None, Place::NetworkDrive(_)) => Reading::Found(State::NetworkDrive(None)),
            _ => Reading::Absent("nie je to tu".to_owned()),
        })
    }

    fn active_name(&self) -> Option<Name> {
        self.active.clone()
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.writes.lock().unwrap().push(place.clone());
        let mut values = self.values.lock().unwrap();
        values.retain(|(p, _)| p != place);
        let nothing = matches!(
            state,
            State::Registry(None)
                | State::Switch(false)
                | State::NetworkLogin(None)
                | State::NetworkDrive(None)
        );
        if !nothing {
            values.push((place.clone(), state.clone()));
        }
        Ok(())
    }
}

/// Jeden koniec spojenia v pamäti. Časový limit nepotrebuje: keď druhá strana skončí, čítanie aj
/// zápis zlyhajú.
pub struct Wire {
    pub reader: PipeReader,
    pub writer: PipeWriter,
}

impl Wire {
    pub fn pair() -> (Self, Self) {
        let (reader, other_writer) = io::pipe().unwrap();
        let (other_reader, writer) = io::pipe().unwrap();
        let other = Self {
            reader: other_reader,
            writer: other_writer,
        };
        (Self { reader, writer }, other)
    }
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.writer.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link for Wire {
    fn limit(&mut self, _: Duration) {}
}

/// Prázdny priečinok iba pre jednu skúšku; na konci sa zmaže.
pub struct TestFolder(pub PathBuf);

impl TestFolder {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-cast-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn records(&self) -> Folder {
        Folder::new(self.0.clone())
    }

    pub fn count(&self) -> usize {
        fs::read_dir(&self.0).unwrap().count()
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Spustí skrytú časť v inom vlákne a vráti druhý koniec spojenia.
pub fn start_helper(computer: &Computer, folder: &Path) -> (Wire, JoinHandle<io::Result<()>>) {
    let (window, mut link) = Wire::pair();
    let (mut computer, folder) = (computer.clone(), folder.to_owned());
    let thread = thread::spawn(move || {
        zora_helper::serve(&mut link, &mut computer, &catalog(), &Folder::new(folder))
    });
    (window, thread)
}

/// Vlastný deterministický generátor (xorshift), aby sa každý beh skúšky dal zopakovať.
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }
}
