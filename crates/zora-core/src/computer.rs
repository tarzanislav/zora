//! Prehľad počítača pre človeka: čo to je za počítač a či je skôr slabší, alebo výkonný.
//!
//! Údaje iba informujú a vychádza z nich návrh ([`crate::audit`]), nič sa podľa nich samo nemení.
//! Nepatrí sem nič, čo by určilo konkrétny kus alebo
//! človeka: sériové číslo, meno konta či počítača ani adresa.

use serde::Deserialize;

use crate::describe::count;
use crate::drive::is_hidden;
use crate::system::Windows;

pub(crate) const GB: u64 = 1 << 30;
/// Hodnota v prehľade, keď sa údaj zistiť nedal.
pub const UNKNOWN: &str = "nezistené";
/// Najdlhší názov, aký sa ukáže celý.
const MAX_NAME: usize = 80;
/// Koľko zariadení s chybou sa vymenuje.
const MAX_DEVICES: usize = 5;

/// Čo sa o počítači zistilo. `None` znamená, že sa to zistiť nedalo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Computer {
    /// Edícia a zostava Windows.
    pub windows: Option<Windows>,
    /// Vydanie, napríklad 25H2.
    pub release: Option<String>,
    /// Číslo opravy za zostavou.
    pub revision: Option<u32>,
    /// Výrobca počítača.
    pub maker: Option<String>,
    /// Model počítača.
    pub model: Option<String>,
    /// Či je to notebook alebo tablet; inak stolný počítač.
    pub portable: Option<bool>,
    /// Batéria.
    pub battery: Option<Battery>,
    /// Koľko percent pôvodnej kapacity batérii ostalo.
    pub battery_health: Option<u8>,
    /// Názov procesora.
    pub processor: Option<String>,
    /// Skutočné jadrá.
    pub cores: Option<u32>,
    /// Vlákna, teda koľko jadier vidí Windows.
    pub threads: Option<u32>,
    /// Pamäť v bajtoch.
    pub memory: Option<u64>,
    /// Či je Windows na SSD; inak je na pevnom disku.
    pub solid: Option<bool>,
    /// Veľkosť a voľné miesto disku s Windows v bajtoch.
    pub disk: Option<(u64, u64)>,
    /// Či počítač spí v režime Modern Standby.
    pub modern_standby: Option<bool>,
    /// Zariadenia bez ovládača alebo s chybou.
    pub devices: Option<Vec<Device>>,
    /// Či obraz kreslí iba základný adaptér Microsoftu, teda bez ovládača grafiky.
    pub basic_graphics: Option<bool>,
    /// Či má počítač Wi-Fi.
    pub wifi: Option<bool>,
    /// Či vidno stopy, že by niečo mohlo používať starý protokol SMB 1. Či je zapnutý, hovorí až stav
    /// jeho voľby.
    pub smb1_used: Option<bool>,
    /// Programy, ktoré sa spúšťajú po prihlásení.
    pub startup: Option<Vec<String>>,
    /// Tie z nich, ktoré ZORA navrhuje vypnúť.
    pub needless: Vec<String>,
    /// Či Windows čaká na reštart.
    pub restart: Option<bool>,
    /// Koľko dní Windows beží bez reštartu.
    pub uptime_days: Option<u32>,
}

/// Batéria počítača.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battery {
    /// Počítač ju nemá.
    Missing,
    /// Nabitie v percentách, ak ho Windows pozná.
    Present(Option<u8>),
}

/// Zariadenie, ktoré nefunguje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Názov z ovládača. Meno, ktoré zariadeniu dal človek, sem nepatrí.
    pub name: Option<String>,
    /// Číslo chyby, rovnaké ako v Správcovi zariadení.
    pub problem: u32,
}

/// Ako na tom počítač je.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Strength {
    /// Málo pamäte alebo jadier, alebo pevný disk.
    Weaker,
    /// Ani slabší, ani výkonný.
    Ordinary,
    /// Dosť pamäte aj jadier a SSD.
    Strong,
}

impl Computer {
    /// Pamäť v GB, zaokrúhlená nahor: časť si berie firmvér a grafika.
    pub(crate) fn memory_gb(&self) -> Option<u64> {
        self.memory.map(|bytes| bytes.div_ceil(GB))
    }

    /// Zatriedenie a jeho dôvody. `None`, keď sa nezistilo nič, podľa čoho sa dá rozhodnúť.
    pub fn strength(&self) -> Option<(Strength, Vec<String>)> {
        // Fakt, či ukazuje na slabší počítač a či stačí na výkonný.
        let facts = [
            self.memory_gb()
                .map(|gb| (format!("{gb} GB pamäte"), gb < 8, gb >= 16)),
            self.cores.map(|n| (cores(n), n <= 2, n >= 6)),
            self.solid.map(|solid| (drive(solid), !solid, solid)),
        ];
        let known = || facts.iter().flatten();
        let texts = |only_weak: bool| {
            let wanted = known().filter(move |(_, weak, _)| *weak || !only_weak);
            wanted.map(|(text, ..)| text.clone()).collect()
        };
        let enough = |fact: &Option<(_, _, bool)>| fact.as_ref().is_some_and(|fact| fact.2);
        if known().next().is_none() {
            None
        } else if known().any(|(_, weak, _)| *weak) {
            Some((Strength::Weaker, texts(true)))
        } else if facts.iter().all(enough) {
            Some((Strength::Strong, texts(false)))
        } else {
            Some((Strength::Ordinary, texts(false)))
        }
    }

    /// Záver jednou vetou.
    pub fn verdict(&self) -> String {
        let Some((strength, reasons)) = self.strength() else {
            return "Výkon počítača sa posúdiť nedá.".to_owned();
        };
        let reasons = reasons.join(", ");
        match strength {
            Strength::Weaker => format!("Slabší počítač: {reasons}."),
            Strength::Ordinary => format!("Bežný počítač: {reasons}."),
            Strength::Strong => format!("Výkonný počítač: {reasons}."),
        }
    }

    /// Prehľad po riadkoch: názov a hodnota.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let gb = |bytes: u64| format!("{} GB", bytes / GB);
        let yes_no = |yes| if yes { "áno" } else { "nie" }.to_owned();
        let kind = self.portable.map(|portable| {
            if portable {
                "notebook"
            } else {
                "stolný počítač"
            }
        });
        let battery = self.battery.map(|battery| match battery {
            Battery::Missing => "bez batérie".to_owned(),
            Battery::Present(None) => "s batériou".to_owned(),
            Battery::Present(Some(percent)) => format!("batéria na {percent} %"),
        });
        let health = self
            .battery_health
            .map(|n| format!("ostalo {n} % kapacity"));
        let days = self.uptime_days.map(|n| format!("beží {}", days(n)));
        let threads = self.threads.map(|n| format!("vlákna: {n}"));
        let disk = self.disk.map(|(size, _)| gb(size));
        let free = self.disk.map(|(_, free)| format!("voľné {}", gb(free)));
        vec![
            ("Windows", or_unknown(self.windows())),
            (
                "Výrobca a model",
                joined([self.maker.clone(), self.model.clone()]),
            ),
            (
                "Druh",
                joined([kind.map(ToOwned::to_owned), battery, health]),
            ),
            (
                "Procesor",
                joined([self.processor.clone(), self.cores.map(cores), threads]),
            ),
            (
                "Pamäť",
                or_unknown(self.memory_gb().map(|n| format!("{n} GB"))),
            ),
            (
                "Disk s Windows",
                joined([self.solid.map(drive), disk, free]),
            ),
            (
                "Modern Standby",
                or_unknown(self.modern_standby.map(yes_no)),
            ),
            (
                "Zariadenia s chybou",
                or_unknown(self.devices.as_deref().map(devices)),
            ),
            (
                "Programy po štarte",
                or_unknown(self.startup.as_ref().map(|all| all.len().to_string())),
            ),
            ("Čaká na reštart", joined([self.restart.map(yes_no), days])),
        ]
    }

    fn windows(&self) -> Option<String> {
        let Windows { edition, build } = self.windows?;
        let mut text = if build >= 22000 { "11 " } else { "" }.to_owned();
        text += &edition.map_or("neznámej edície".to_owned(), |edition| {
            edition.to_string()
        });
        if let Some(release) = &self.release {
            text += &format!(" {release}");
        }
        text += &format!(", zostava {build}");
        if let Some(revision) = self.revision {
            text += &format!(".{revision}");
        }
        Some(text)
    }
}

/// Názov, ktorý do Windows alebo do súboru zapísal výrobca: na jednom riadku, bez zbytočných medzier a nie dlhší než
/// [`MAX_NAME`]. Prázdny a nevyplnený je `None`.
pub fn name(text: &str) -> Option<String> {
    let text = text.replace(is_hidden, " ");
    let words: Vec<&str> = text.split_whitespace().collect();
    let text: String = words.join(" ").chars().take(MAX_NAME).collect();
    let blank = [
        "",
        "default string",
        "not applicable",
        "none",
        "system manufacturer",
        "system product name",
        "to be filled by o.e.m.",
        "unknown",
    ];
    (!blank.contains(&text.to_lowercase().as_str())).then_some(text)
}

/// Či je chyba zariadenia naozaj chyba. Zariadenie vypnuté človekom alebo vo firmvéri (22, 29),
/// odpojené (45) a pripravené na odobratie (47) je v poriadku.
pub fn is_fault(problem: u32) -> bool {
    !matches!(problem, 0 | 22 | 29 | 45 | 47)
}

/// Počet záznamov v odpovedi Windows, kde každý začína druhom a vlastnou dĺžkou (dve čísla po štyri
/// bajty). Skrátená alebo nezmyselná odpoveď je `None`.
pub fn count_records(mut bytes: &[u8]) -> Option<u32> {
    let mut count = 0;
    while !bytes.is_empty() {
        let size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
        let size = usize::try_from(size).ok().filter(|size| *size >= 8)?;
        bytes = bytes.get(size..)?;
        count += 1;
    }
    (count > 0).then_some(count)
}

/// Koľko percent pôvodnej kapacity batérii ostalo. `None`, keď výrobca údaje nevyplnil.
pub fn battery_health(original: u32, today: u32) -> Option<u8> {
    let known = |n| n > 0 && n < u32::MAX;
    let percent = 100 * u64::from(today) / u64::from(original.max(1));
    (known(original) && known(today)).then_some(percent.min(100) as u8)
}

pub(crate) fn days(n: u32) -> String {
    count(n as usize, ["deň", "dni", "dní"])
}

fn cores(n: u32) -> String {
    count(n as usize, ["jadro", "jadrá", "jadier"])
}

fn drive(solid: bool) -> String {
    if solid { "SSD" } else { "pevný disk" }.to_owned()
}

fn devices(devices: &[Device]) -> String {
    if devices.is_empty() {
        return "žiadne".to_owned();
    }
    format!("{} – {}", devices.len(), names(devices))
}

/// Zariadenia s tým, čo im je. Vymenuje iba prvé.
pub(crate) fn names(devices: &[Device]) -> String {
    let text = |device: &Device| {
        let name = device.name.as_deref().unwrap_or("neznáme zariadenie");
        match device.problem {
            1 | 18 | 28 => format!("{name} (bez ovládača)"),
            problem => format!("{name} (chyba {problem})"),
        }
    };
    let shown: Vec<String> = devices.iter().take(MAX_DEVICES).map(text).collect();
    listed(shown, devices.len())
}

/// Vymenované názvy a koľko ich je ešte.
pub(crate) fn listed(shown: Vec<String>, all: usize) -> String {
    let more = match all - shown.len() {
        0 => String::new(),
        more => format!(" a ďalšie: {more}"),
    };
    format!("{}{more}", shown.join(", "))
}

fn or_unknown(text: Option<String>) -> String {
    text.unwrap_or_else(|| UNKNOWN.to_owned())
}

/// Známe časti vedľa seba.
fn joined<const N: usize>(parts: [Option<String>; N]) -> String {
    let known: Vec<String> = parts.into_iter().flatten().collect();
    or_unknown((!known.is_empty()).then(|| known.join(", ")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::catalog::Edition;

    fn computer(gb: u64, cores: u32, solid: bool) -> Computer {
        Computer {
            memory: Some(gb * GB),
            cores: Some(cores),
            solid: Some(solid),
            ..Computer::default()
        }
    }

    #[test]
    fn strength_follows_the_weakest_part() {
        use Strength::{Ordinary, Strong, Weaker};
        for (computer, strength, reasons) in [
            (computer(4, 4, false), Weaker, "4 GB pamäte, pevný disk"),
            (computer(32, 16, false), Weaker, "pevný disk"),
            (computer(16, 2, true), Weaker, "2 jadrá"),
            (computer(7, 8, true), Weaker, "7 GB pamäte"),
            (computer(8, 4, true), Ordinary, "8 GB pamäte, 4 jadrá, SSD"),
            (
                computer(15, 8, true),
                Ordinary,
                "15 GB pamäte, 8 jadier, SSD",
            ),
            (
                computer(16, 5, true),
                Ordinary,
                "16 GB pamäte, 5 jadier, SSD",
            ),
            (computer(16, 6, true), Strong, "16 GB pamäte, 6 jadier, SSD"),
        ] {
            let (found, why) = computer.strength().unwrap();
            assert_eq!((found, why.join(", ").as_str()), (strength, reasons));
        }
        let weaker = computer(4, 1, true).verdict();
        assert_eq!(weaker, "Slabší počítač: 4 GB pamäte, 1 jadro.");
    }

    #[test]
    fn missing_data_never_make_a_strong_computer() {
        let mut half = computer(64, 32, true);
        half.solid = None;
        assert_eq!(half.verdict(), "Bežný počítač: 64 GB pamäte, 32 jadier.");
        // Časť pamäte si berie grafika, Windows vtedy hlási o niečo menej.
        half.memory = Some(8 * GB - 1);
        assert_eq!(half.verdict(), "Bežný počítač: 8 GB pamäte, 32 jadier.");
        let nothing = Computer::default();
        assert_eq!(nothing.verdict(), "Výkon počítača sa posúdiť nedá.");
        for (name, value) in nothing.rows() {
            assert_eq!(value, UNKNOWN, "{name}");
        }
    }

    #[test]
    fn rows_are_for_people() {
        let mut computer = Computer {
            windows: Some(Windows {
                edition: Some(Edition::Pro),
                build: 26200,
            }),
            release: Some("25H2".to_owned()),
            revision: Some(1234),
            maker: Some("Výrobca".to_owned()),
            model: Some("Model 5".to_owned()),
            portable: Some(true),
            battery: Some(Battery::Present(Some(80))),
            battery_health: Some(91),
            processor: Some("Procesor 3".to_owned()),
            threads: Some(8),
            disk: Some((476 * GB + GB / 2, 100 * GB)),
            modern_standby: Some(false),
            devices: Some(Vec::new()),
            startup: Some(vec!["Vymyslený".to_owned()]),
            restart: Some(true),
            uptime_days: Some(3),
            ..computer(16, 4, true)
        };
        let values = |computer: &Computer| computer.rows().into_iter().map(|row| row.1);
        assert_eq!(
            values(&computer).collect::<Vec<_>>(),
            [
                "11 Pro 25H2, zostava 26200.1234",
                "Výrobca, Model 5",
                "notebook, batéria na 80 %, ostalo 91 % kapacity",
                "Procesor 3, 4 jadrá, vlákna: 8",
                "16 GB",
                "SSD, 476 GB, voľné 100 GB",
                "nie",
                "žiadne",
                "1",
                "áno, beží 3 dni",
            ]
        );
        let device = |name: Option<&str>, problem| Device {
            name: name.map(ToOwned::to_owned),
            problem,
        };
        let mut broken = vec![device(Some("Sieťová karta"), 28), device(None, 43)];
        computer.devices = Some(broken.clone());
        assert!(values(&computer).any(
            |value| value == "2 – Sieťová karta (bez ovládača), neznáme zariadenie (chyba 43)"
        ));
        broken.resize(9, device(None, 10));
        computer.devices = Some(broken);
        assert!(values(&computer).any(|value| value.ends_with("(chyba 10) a ďalšie: 4")));
    }

    #[test]
    fn names_from_windows_are_tidied() {
        assert_eq!(
            name("  Procesor(R)   i5\r\n@ 2 GHz "),
            Some("Procesor(R) i5 @ 2 GHz".to_owned())
        );
        for blank in ["", " \t", "To Be Filled By O.E.M.", "Default string"] {
            assert_eq!(name(blank), None);
        }
        assert_eq!(name(&"ž".repeat(500)).unwrap().chars().count(), MAX_NAME);
    }

    #[test]
    fn broken_answers_are_unknown() {
        let record = |size: u32, rest: usize| {
            let head = [0, size].map(u32::to_le_bytes).concat();
            [head, vec![7; rest]].concat()
        };
        let good = [record(48, 40), record(8, 0), record(48, 40)].concat();
        assert_eq!(count_records(&good), Some(3));
        for bad in [
            Vec::new(),
            vec![0; 7],
            record(0, 40),
            record(7, 40),
            record(49, 40),
            record(u32::MAX, 40),
            [good, vec![1]].concat(),
        ] {
            assert_eq!(count_records(&bad), None, "{bad:?}");
        }
    }
}
