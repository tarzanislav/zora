//! Rozhranie, cez ktoré jadro vidí počítač.

use std::fmt;

use crate::catalog::Edition;
use crate::names::Name;
use crate::state::{Place, State};

/// Windows na tomto počítači.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Windows {
    /// Edícia; `None` je edícia, ktorú katalóg nepozná.
    pub edition: Option<Edition>,
    /// Číslo zostavy.
    pub build: u32,
}

/// Čo sa pri čítaní zistilo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Stav. Aj chýbajúca hodnota registra je stav.
    Found(State),
    /// Na tomto počítači to nie je, napríklad chýba služba. Text je dôvod pre používateľa.
    Absent(String),
}

/// Prečo sa čítanie alebo zápis nepodaril.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemError {
    /// Chýbajú práva alebo zmenu blokuje správca.
    Denied,
    /// Údaj je iného druhu, než ZORA pozná.
    UnexpectedType,
    /// Iný dôvod, zrozumiteľne opísaný.
    Other(String),
}

impl fmt::Display for SystemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Denied => "Windows prístup odmietol",
            Self::UnexpectedType => "údaj je iného typu, než ZORA čaká",
            Self::Other(reason) => reason,
        })
    }
}

impl std::error::Error for SystemError {}

/// Počítač, ako ho potrebuje jadro.
pub trait System {
    /// Zistí edíciu a zostavu Windows.
    fn windows(&self) -> Result<Windows, SystemError>;

    /// Prečíta celý stav miesta. Pri napájaní vráti všetky plány, GUID malými písmenami.
    fn read(&self, place: &Place) -> Result<Reading, SystemError>;

    /// Názov časového pásma pre človeka, ak ho Windows pozná.
    fn time_zone_name(&self, _id: &str) -> Option<String> {
        None
    }

    /// Názov, pod ktorým počítač práve beží. Od nastaveného sa líši, kým sa po zmene nereštartuje.
    fn active_name(&self) -> Option<Name> {
        None
    }

    /// Prečo sa miesto na tomto počítači nemá meniť, hoci jeho stav sa prečítať dá, napríklad že počítač
    /// nemá Wi-Fi. Na vrátenie toho, čo sa už zmenilo, to vplyv nemá.
    fn obstacle(&self, _place: &Place) -> Option<String> {
        None
    }

    /// Čo má človek o mieste vedieť: kedy vznikol posledný bod obnovenia alebo čo ešte môže používať
    /// SMB 1.
    fn remark(&self, _place: &Place) -> Option<String> {
        None
    }

    /// Či tento stav miesta zapísala ZORA a jej záznam to dokazuje. Iný mohol určiť správca počítača.
    fn is_own(&self, _place: &Place, _state: &State) -> bool {
        false
    }

    /// Zapíše stav.
    ///
    /// - Hodnota registra `None` sa zmaže.
    /// - Časti stavu označené `None` a neuvedené plány napájania sa nesmú zmeniť.
    /// - Pri službe treba na skutočné zastavenie či spustenie počkať. Zakázaná služba sa
    ///   spustiť nedá, preto sa pred spustením najprv mení spôsob spúšťania.
    /// - `Ok` neznamená, že zmena platí; jadro ju vždy prečíta späť.
    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError>;

    /// Prepíše heslo k sieťovému disku, ak nejaké má. Volá sa, keď ho už netreba, aj keď sa
    /// nepoužilo.
    fn forget_password(&mut self) {}
}

/// Zmena, ktorá sa nepodarila.
pub(crate) struct Failure {
    pub reason: String,
    /// Či je na mieste znova stav spred zmeny.
    pub restored: bool,
}

/// Prečíta z miesta tie časti stavu, ktoré má aj `shape`.
pub(crate) fn observe(
    system: &dyn System,
    place: &Place,
    shape: &State,
) -> Result<State, SystemError> {
    match system.read(place)? {
        Reading::Found(state) => Ok(state.limited_to(shape)),
        Reading::Absent(reason) => Err(SystemError::Other(reason)),
    }
}

/// Zapíše `to` a overí to. Ak sa zmena nepodarí, vráti `from`: aj odmietnutý zápis mohol niečo
/// zmeniť, napríklad iba prvý z viacerých plánov napájania.
pub(crate) fn change(
    system: &mut dyn System,
    place: &Place,
    from: &State,
    to: &State,
) -> Result<(), Failure> {
    let result = system.write(place, to).and_then(|()| {
        if observe(system, place, to)? == *to {
            Ok(())
        } else {
            Err(SystemError::Other(
                "Windows zápis prijal, ale zmenu nevykonal".to_owned(),
            ))
        }
    });
    result.map_err(|error| Failure {
        reason: error.to_string(),
        restored: put_back(system, place, from),
    })
}

/// Dostane miesto do stavu `state` a povie, či tam naozaj je. Bez potreby nezapisuje.
pub(crate) fn put_back(system: &mut dyn System, place: &Place, state: &State) -> bool {
    let holds = |system: &dyn System| observe(system, place, state).is_ok_and(|now| now == *state);
    // Výsledok zápisu netreba: rozhoduje iba to, čo sa potom prečíta.
    holds(system) || {
        let _ = system.write(place, state);
        holds(system)
    }
}
