//! Snímka stavu: čo je v počítači nastavené a nainštalované, po oblastiach. Zo súkromných hodnôt a z miest,
//! ktoré katalóg nepozná, je v nej iba druh, dĺžka a krátky odtlačok.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zora_core::apps::App;
use zora_core::catalog::{Hive, Operation, ServiceStart, Setting};
use zora_core::describe::Words;
use zora_core::hidden::trace;
use zora_core::startup::{Found, Mark};
use zora_core::state::{Place, ServiceState, State};
use zora_core::system::Reading;

use crate::text::Cleaner;

/// Najviac položiek v jednej oblasti. Skutočný počítač ich má niekoľko sto.
pub const MAX_FACTS: usize = 5000;
/// Stav služby.
pub const RUNS: &str = "beží";
/// Stav služby.
pub const STANDS: &str = "stojí";
/// Poznámka Windows o vypnutom programe po štarte.
const OFF: [u8; 12] = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Oblasť, ktorá sa číta naraz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Area {
    /// Spôsob spúšťania služieb.
    Services,
    /// Ktoré služby bežia.
    Running,
    /// Miesta, ktoré mení katalóg, okrem služieb a pomalých.
    Settings,
    /// Politiky a kľúče, ktoré po reštarte niečo dokončia.
    Policies,
    /// Programy po štarte.
    Startup,
    /// Nainštalované programy.
    Programs,
    /// Aplikácie konta, ktoré vie ZORA odobrať.
    Apps,
    /// Sieťové disky, iba písmená.
    Drives,
    /// Naplánované úlohy.
    Tasks,
    /// Drobnosti o počítači.
    Computer,
}

impl Area {
    /// Všetky, od najrýchlejších.
    pub const ALL: [Self; 10] = [
        Self::Settings,
        Self::Services,
        Self::Running,
        Self::Policies,
        Self::Startup,
        Self::Programs,
        Self::Apps,
        Self::Drives,
        Self::Computer,
        Self::Tasks,
    ];

    /// Názov do prehľadu.
    pub fn name(self) -> &'static str {
        match self {
            Self::Services => "služby",
            Self::Running => "bežiace služby",
            Self::Settings => "miesta volieb",
            Self::Policies => "politiky",
            Self::Startup => "programy po štarte",
            Self::Programs => "programy",
            Self::Apps => "aplikácie konta",
            Self::Drives => "sieťové disky",
            Self::Tasks => "úlohy",
            Self::Computer => "počítač",
        }
    }
}

/// Jedna položka.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    /// Čo to je, pre človeka.
    pub label: String,
    /// Dnešný stav slovami.
    pub text: String,
    /// Odtlačok toho, čo v texte nie je.
    pub trace: u32,
    /// Presný stav miesta z katalógu, na porovnanie so záznamom ZORY. Na disk nejde.
    #[serde(skip)]
    pub state: Option<State>,
}

impl PartialEq for Fact {
    fn eq(&self, other: &Self) -> bool {
        (&self.text, self.trace) == (&other.text, other.trace)
    }
}

impl Fact {
    /// Položka, o ktorej text hovorí všetko.
    pub fn new(label: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            text: text.into(),
            trace: 0,
            state: None,
        }
    }
}

/// Položky jednej oblasti podľa kľúča, ktorý sa nemení.
pub type Facts = BTreeMap<String, Fact>;

/// Celá snímka. Oblasť, ktorá sa nedala prečítať, v nej chýba.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Snapshot(pub BTreeMap<Area, Facts>);

impl Snapshot {
    /// Položky oblasti; `None`, keď sa nedala prečítať.
    pub fn area(&self, area: Area) -> Option<&Facts> {
        self.0.get(&area)
    }

    /// Počty do prehľadu.
    pub fn counts(&self) -> String {
        let counts = Area::ALL.into_iter().filter_map(|area| {
            let facts = self.area(area).filter(|_| area != Area::Computer)?;
            let count = match area {
                Area::Running => facts.values().filter(|fact| fact.text == RUNS).count(),
                _ => facts.len(),
            };
            Some(format!("{} {count}", area.name()))
        });
        counts.collect::<Vec<_>>().join(", ")
    }
}

/// Kde v snímke je miesto z katalógu alebo zo záznamu ZORY. `None`: Dohľad ho nečíta. Bod obnovenia a SMB 1
/// vie Windows povedať až po niekoľkých sekundách práce a k serveru by sa muselo vypísať meno.
pub fn locate(place: &Place) -> Option<(Area, String)> {
    Some(match place {
        Place::Service(name) => (Area::Services, name.to_lowercase()),
        Place::Startup(item) => (Area::Startup, item.to_string().to_lowercase()),
        Place::NetworkDrive(letter) => (Area::Drives, char::from(*letter).to_string()),
        Place::RestorePoint | Place::Smb1 | Place::NetworkLogin(_) => return None,
        Place::Registry { hive, key, value } => (
            Area::Settings,
            registry_key(*hive, key, value).to_lowercase(),
        ),
        Place::Power { subgroup, setting } => (
            Area::Settings,
            format!("napájanie {subgroup} {setting}").to_lowercase(),
        ),
        other => (Area::Settings, format!("{other:?}").to_lowercase()),
    })
}

/// Celá cesta k hodnote registra.
pub fn registry_key(hive: Hive, key: &str, value: &str) -> String {
    let hive = match hive {
        Hive::LocalMachine => "HKLM",
        Hive::CurrentUser => "HKCU",
    };
    format!(r"{hive}\{key}\{value}")
}

/// Ktorým voľbám katalógu patrí miesto v snímke.
pub fn choices(catalog: &[Setting], area: Area, key: &str) -> Vec<String> {
    let own = |operation: &Operation| {
        let place = operation.place().and_then(|place| locate(&place));
        place.is_some_and(|(own, place)| own == area && place == key)
    };
    let settings = catalog.iter();
    let settings = settings.filter(|setting| setting.operations.iter().any(own));
    settings.map(|setting| setting.id.clone()).collect()
}

/// Miesta volieb z katalógu, okrem služieb, tie majú vlastnú oblasť.
pub fn settings(words: &Words<'_>, text: &Cleaner) -> Facts {
    let mut facts = Facts::new();
    let operations = words.catalog.iter().flat_map(|setting| &setting.operations);
    for place in operations.filter_map(Operation::place) {
        let Some((Area::Settings, key)) = locate(&place) else {
            continue;
        };
        if facts.contains_key(&key) {
            continue;
        }
        let fact = match words.system.read(&place) {
            Ok(Reading::Found(state)) => described(words, text, &place, state),
            Ok(Reading::Absent(_)) => Fact::new(text.path(&key), "na tomto počítači nie je"),
            Err(error) => Fact::new(
                text.path(&key),
                format!("nedá sa čítať: {}", text.text(&error.to_string())),
            ),
        };
        facts.insert(key, fact);
    }
    facts
}

fn described(words: &Words<'_>, text: &Cleaner, place: &Place, state: State) -> Fact {
    let values = words.public_values(place, &state);
    let label = match (&values[..], place) {
        // Pri registri povie presné miesto viac než slová, tie môžu mať dve voľby rovnaké.
        ([(name, _)], Place::Registry { hive, key, value }) => {
            format!("{name} [{}]", text.path(&registry_key(*hive, key, value)))
        }
        ([(name, _), ..], _) => name.clone(),
        ([], _) => "napájanie".to_owned(),
    };
    let texts = values.iter().map(|(name, value)| match values.len() {
        1 => value.clone(),
        _ => format!("{name}: {value}"),
    });
    let shown = text.text(&texts.collect::<Vec<_>>().join("; "));
    // Čo v texte nie je, napríklad súkromný názov, sa pozná iba podľa odtlačku.
    let whole = serde_json::to_vec(&state).unwrap_or_default();
    Fact {
        label,
        text: shown,
        trace: trace(&whole),
        state: Some(state),
    }
}

/// Spôsob spúšťania slovom.
pub fn start(start: Option<ServiceStart>) -> &'static str {
    match start {
        Some(ServiceStart::Automatic) => "automaticky",
        Some(ServiceStart::AutomaticDelayed) => "automaticky, oneskorene",
        Some(ServiceStart::Manual) => "ručne",
        Some(ServiceStart::Disabled) => "zakázané",
        None => "nezistené",
    }
}

/// Služba do oboch oblastí: spôsob spúšťania a či beží.
pub fn service(
    text: &Cleaner,
    name: &str,
    start_kind: Option<ServiceStart>,
    running: bool,
) -> [(String, Fact); 2] {
    let label = format!("služba {}", text.name(name));
    let key = name.to_lowercase();
    let state = start_kind.map(|start| {
        State::Service(ServiceState {
            start,
            running: Some(running),
        })
    });
    let own = Fact {
        state,
        ..Fact::new(label.clone(), start(start_kind))
    };
    let run = Fact::new(label, if running { RUNS } else { STANDS });
    [(key.clone(), own), (key, run)]
}

/// Programy po štarte. Príkaz sa nezapíše, pozná sa iba, že sa zmenil.
pub fn startup(text: &Cleaner, found: &Found) -> Facts {
    let programs = found.programs.iter().map(|program| {
        let on = if program.on { "zapnutý" } else { "vypnutý" };
        // Poznámky Windows sa porovnávajú iba podľa toho, či sa program spúšťa.
        let mark = if program.on { None } else { Some(&OFF[..]) };
        let fact = Fact {
            trace: trace(program.command.as_bytes()),
            state: Mark::read(mark).map(State::Startup),
            ..Fact::new(
                format!("po štarte {}", text.name(&program.item.to_string())),
                on,
            )
        };
        (program.item.to_string().to_lowercase(), fact)
    });
    programs.collect()
}

/// Aplikácie konta, o ktorých vie katalóg upratovania.
pub fn apps(apps: &[App], has: impl Fn(&str) -> Result<bool, String>) -> Result<Facts, String> {
    let mut facts = Facts::new();
    for app in apps {
        if has(&app.family)? {
            let fact = Fact::new(format!("aplikácia {}", app.name), "v konte");
            facts.insert(app.family.to_lowercase(), fact);
        }
    }
    Ok(facts)
}
