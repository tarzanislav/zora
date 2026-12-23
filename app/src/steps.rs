//! Kroky programu pre podrobný denník: každý zápis, a z čítania to, čo zlyhalo alebo trvalo dlho.
//! Hodnoty v ňom nie sú, tie sú v zázname behu.

use std::time::{Duration, Instant};

use zora_core::names::Name;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::diary;

/// Čítanie, ktoré trvá dlhšie, stojí za riadok.
const SLOW: Duration = Duration::from_millis(100);

/// Počítač, ktorého zmeny sa zapisujú do denníka.
pub struct Watched<S>(pub S);

/// Miesto bez súkromných údajov: kľúč registra je z katalógu, pri ostatných stačí druh. V mene kľúča
/// údajov k serveru je totiž server.
fn name(place: &Place) -> String {
    match place {
        Place::Registry { hive, key, value } => format!(r"{hive:?}\{key}\{value}"),
        _ => {
            let kind = format!("{place:?}");
            kind.chars().take_while(|c| c.is_alphanumeric()).collect()
        }
    }
}

fn milliseconds(start: Instant) -> u128 {
    start.elapsed().as_millis()
}

impl<S: System> System for Watched<S> {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.0.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        let start = Instant::now();
        let result = self.0.read(place);
        match &result {
            Err(error) => {
                let what = format!("čítanie {} po {} ms", name(place), milliseconds(start));
                diary::foreign(&format!("nedá sa zistiť: {what}: "), &error.to_string());
            }
            Ok(_) if start.elapsed() >= SLOW => {
                diary::note(&format!(
                    "čítanie {}: {} ms",
                    name(place),
                    milliseconds(start)
                ));
            }
            Ok(_) => {}
        }
        result
    }

    fn time_zone_name(&self, id: &str) -> Option<String> {
        self.0.time_zone_name(id)
    }

    fn active_name(&self) -> Option<Name> {
        self.0.active_name()
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        let start = Instant::now();
        let result = self.0.write(place, state);
        let what = format!("zápis {} po {} ms", name(place), milliseconds(start));
        match &result {
            // Či zmena naozaj platí, sa hneď potom prečíta; výsledok je pri voľbe.
            Ok(()) => diary::note(&format!("{what}: prijatý, overuje sa")),
            Err(error) => diary::trouble(&what, &error.to_string()),
        }
        result
    }

    fn forget_password(&mut self) {
        self.0.forget_password();
    }
}
