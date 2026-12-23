//! Konto a jeho balíky v pamäti; používajú ho aj skúšky okna.

use std::cell::RefCell;

use zora_core::apps::Packages;

pub const GAME: &str = "Microsoft.MicrosoftSolitaireCollection_8wekyb3d8bbwe";
pub const WEATHER: &str = "Microsoft.BingWeather_8wekyb3d8bbwe";

/// Konto v pamäti: ktoré balíky má, ktoré sú v počítači a ako sa má Windows správať.
#[derive(Default)]
pub struct Account {
    pub own: RefCell<Vec<String>>,
    pub computer: RefCell<Vec<String>>,
    pub running: bool,
    /// Windows hlási chybu; s `works` napriek nej prácu urobí.
    pub error: Option<&'static str>,
    pub works: bool,
    /// Balíky, ktoré v počítači sú, ale na nové kontá nečakajú.
    pub others_only: bool,
    /// Či sa nedá zistiť, čo v počítači je.
    pub blind: bool,
    pub calls: RefCell<Vec<String>>,
}

impl Account {
    pub fn new() -> Self {
        let all = [GAME, WEATHER].map(ToOwned::to_owned).to_vec();
        Self {
            own: RefCell::new(all.clone()),
            computer: RefCell::new(all),
            works: true,
            ..Self::default()
        }
    }

    fn act(&self, call: String, act: impl FnOnce()) -> Result<(), String> {
        self.calls.borrow_mut().push(call);
        if self.works {
            act();
        }
        self.error.map_or(Ok(()), |error| Err(error.to_owned()))
    }
}

impl Packages for Account {
    fn find(&self, family: &str) -> Result<Option<String>, String> {
        let own = self.own.borrow();
        let found = own.iter().find(|other| *other == family);
        Ok(found.map(|family| format!("{family}!1.0")))
    }

    fn is_prepared(&self, family: &str) -> Result<bool, String> {
        Ok(self.is_staged(family)? && !self.others_only)
    }

    fn is_staged(&self, package: &str) -> Result<bool, String> {
        if self.blind {
            return Err("nedá sa zistiť".to_owned());
        }
        let family = package.trim_end_matches("!1.0");
        Ok(self.computer.borrow().iter().any(|other| other == family))
    }

    fn is_running(&self, _: &str) -> Result<bool, String> {
        Ok(self.running)
    }

    fn remove(&self, package: &str) -> Result<(), String> {
        self.act(format!("odober {package}"), || {
            let family = package.trim_end_matches("!1.0");
            self.own.borrow_mut().retain(|other| other != family);
        })
    }

    fn register(&self, family: &str) -> Result<(), String> {
        self.act(format!("vráť {family}"), || {
            if self.computer.borrow().iter().any(|other| other == family) {
                self.own.borrow_mut().push(family.to_owned());
            }
        })
    }
}
