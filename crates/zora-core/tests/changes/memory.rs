//! Napodobnený počítač v pamäti. Vie aj zlyhať tak, ako vie zlyhať skutočný.

use std::cell::Cell;

use zora_core::catalog::Edition;
use zora_core::names::Name;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

/// Ako sa miesto správa pri prístupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Čítanie je odmietnuté.
    DenyRead,
    /// Údaj je typu, ktorý ZORA nepozná.
    StrangeType,
    /// Toľko zápisov prejde, ďalšie sú odmietnuté.
    DenyWritesAfter(u32),
    /// Zápis ohlási úspech, ale nič nezmení.
    IgnoreWrites,
    /// Prvý zápis zmení iba časť (prvý plán napájania, spúšťanie služby, zvuky bez schémy) a skončí chybou.
    BreakFirstWrite,
    /// Služba prijme nový spôsob spúšťania, ale nikdy sa nespustí.
    NeverStarts,
}

pub struct Memory {
    pub windows: Result<Windows, SystemError>,
    /// Názov, ktorý platí do reštartu.
    pub active: Option<Name>,
    /// Čo podľa záznamov zapísala ZORA.
    pub own: Vec<(Place, State)>,
    places: Vec<(Place, State)>,
    faults: Vec<(Place, Fault)>,
    /// Miesta všetkých pokusov o zápis v poradí.
    pub log: Vec<Place>,
    reads: Cell<usize>,
}

impl Memory {
    pub fn new(places: Vec<(Place, State)>) -> Self {
        Self {
            windows: Ok(Windows {
                edition: Some(Edition::Education),
                build: 26100,
            }),
            active: None,
            own: Vec::new(),
            places,
            faults: Vec::new(),
            log: Vec::new(),
            reads: Cell::new(0),
        }
    }

    pub fn with_fault(mut self, place: &Place, fault: Fault) -> Self {
        self.faults.push((place.clone(), fault));
        self
    }

    pub fn repair(&mut self) {
        self.faults.clear();
    }

    /// Zmena, ktorú urobil niekto iný než ZORA.
    pub fn set(&mut self, place: &Place, state: State) {
        self.places.retain(|(p, _)| p != place);
        self.places.push((place.clone(), state));
    }

    pub fn remove(&mut self, place: &Place) {
        self.places.retain(|(p, _)| p != place);
    }

    pub fn get(&self, place: &Place) -> Option<&State> {
        self.places.iter().find(|(p, _)| p == place).map(|(_, s)| s)
    }

    pub fn writes(&self) -> usize {
        self.log.len()
    }

    pub fn reads(&self) -> usize {
        self.reads.get()
    }

    fn fault(&mut self, place: &Place) -> Option<&mut Fault> {
        self.faults
            .iter_mut()
            .find(|(p, _)| p == place)
            .map(|(_, f)| f)
    }
}

impl System for Memory {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.windows.clone()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        self.reads.set(self.reads.get() + 1);
        if self.faults.contains(&(place.clone(), Fault::DenyRead)) {
            return Err(SystemError::Denied);
        }
        if self.faults.contains(&(place.clone(), Fault::StrangeType)) {
            return Err(SystemError::UnexpectedType);
        }
        Ok(match (self.get(place), place) {
            (Some(state), _) => Reading::Found(state.clone()),
            (None, Place::Registry { .. }) => Reading::Found(State::Registry(None)),
            (None, Place::NetworkLogin(_)) => Reading::Found(State::NetworkLogin(None)),
            (None, Place::NetworkDrive(_)) => Reading::Found(State::NetworkDrive(None)),
            (None, _) => Reading::Absent("na tomto počítači to nie je".to_owned()),
        })
    }

    fn active_name(&self) -> Option<Name> {
        self.active.clone()
    }

    fn is_own(&self, place: &Place, state: &State) -> bool {
        self.own.contains(&(place.clone(), state.clone()))
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.log.push(place.clone());
        let mut broken = false;
        match self.fault(place) {
            Some(Fault::DenyWritesAfter(0)) => return Err(SystemError::Denied),
            Some(Fault::DenyWritesAfter(left)) => *left -= 1,
            Some(Fault::IgnoreWrites) => return Ok(()),
            Some(Fault::BreakFirstWrite) => {
                broken = true;
                self.faults.retain(|(p, _)| p != place);
            }
            Some(Fault::NeverStarts) => {
                broken = matches!(state, State::Service(new) if new.running == Some(true));
            }
            Some(Fault::DenyRead | Fault::StrangeType) | None => {}
        }
        let mut now = self.get(place).cloned();
        match (now.as_mut(), state) {
            (Some(State::Service(now)), State::Service(new)) => {
                now.start = new.start;
                if let (Some(running), false) = (new.running, broken) {
                    now.running = Some(running);
                }
            }
            (Some(State::Power(now)), State::Power(new)) => {
                let count = if broken { 1 } else { new.len() };
                for (plan, new) in new.iter().take(count) {
                    let Some(now) = now.get_mut(plan) else {
                        return Err(SystemError::Other("plán neexistuje".to_owned()));
                    };
                    now.ac = new.ac.or(now.ac);
                    now.dc = new.dc.or(now.dc);
                }
            }
            (Some(State::Sounds(now)), State::Sounds(new)) => {
                for (program, events) in &new.programs {
                    for (event, sound) in events {
                        let place = now.programs.get_mut(program).and_then(|p| p.get_mut(event));
                        let Some(place) = place else {
                            return Err(SystemError::Other("zvuk zmizol".to_owned()));
                        };
                        *place = sound.clone();
                    }
                }
                if !broken {
                    now.scheme = new.scheme.clone();
                }
            }
            // Bod obnovenia vie iba pribudnúť.
            (Some(State::RestorePoint(now)), State::RestorePoint(new)) => {
                now.on = new.on;
                if !broken {
                    now.point = new.point.filter(|fresh| *fresh).or(now.point);
                }
            }
            (None, State::Service(_) | State::Power(_) | State::Sounds(_)) => {
                return Err(SystemError::Other("na tomto počítači to nie je".to_owned()));
            }
            _ => now = Some(state.clone()),
        }
        self.remove(place);
        // Zmazaná hodnota registra po sebe nič nenechá.
        match now {
            Some(state) if state != State::Registry(None) => self.set(place, state),
            _ => {}
        }
        if broken {
            Err(SystemError::Other("spojenie sa prerušilo".to_owned()))
        } else {
            Ok(())
        }
    }
}
