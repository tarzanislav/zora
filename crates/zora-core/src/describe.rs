//! Zrozumiteľný opis zmeny: „z čoho na čo“.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::background::{Background, Mode};
use crate::browsers;
use crate::catalog::{
    BrowserOperation, ExplorerOption, Hive, Operation, RegistryData, Restart, ServiceStart,
    Setting, SpecialOperation, StartupOperation, TextOperation, VisualEffect,
};
use crate::names::Named;
use crate::smb1::Part;
use crate::state::{Place, PowerValues, State};
use crate::system::System;

/// Jedna zmenená časť miesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Čo sa mení, napríklad „vypnutie obrazovky v sieti“.
    pub name: String,
    /// Z čoho, napríklad „po 5 min“.
    pub from: String,
    /// Na čo.
    pub to: String,
    /// Čo patrí do záznamu pre človeka namiesto hodnôt, ktoré v ňom byť nesmú.
    pub private: Option<Private>,
}

/// Čím sa v zázname pre človeka nahradia súkromné hodnoty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Private {
    /// Názov: vidno iba, ktorý bol pôvodný a ktorý nový.
    Name,
    /// Tieto slová, z čoho a na čo.
    Words(&'static str, &'static str),
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} → {}", self.name, self.from, self.to)
    }
}

/// Kedy sa zmena prejaví, napríklad „po reštarte počítača“. `None` znamená, že hneď.
pub fn takes_effect(restart: Restart) -> Option<&'static str> {
    match restart {
        Restart::None => None,
        Restart::Explorer => Some("po novom spustení Prieskumníka"),
        Restart::SignOut => Some("po odhlásení a prihlásení"),
        Restart::NextSignIn => Some("pri ďalšom prihlásení"),
        Restart::Computer => Some("po reštarte počítača"),
    }
}

/// Počet so slovom v správnom tvare: pre jednu, dve až štyri a ostatné.
pub fn count(n: usize, [one, few, many]: [&str; 3]) -> String {
    let word = match n {
        1 => one,
        2..=4 => few,
        _ => many,
    };
    format!("{n} {word}")
}

/// Technický názov toho, čo operácia mení, na dohľadanie mimo ZORY. Efekty a voľby Prieskumníka
/// taký nemajú, menia sa volaním Windows.
pub fn technical(operation: &Operation) -> Option<String> {
    Some(match operation {
        Operation::Text(TextOperation { name, .. })
        | Operation::Browser(BrowserOperation { name, .. })
            if name.is_in_browsers() =>
        {
            match operation.place()? {
                Place::Registry {
                    hive: root,
                    key,
                    value,
                } => {
                    format!(r"{}\{key}\{value} (REG_SZ)", hive(root))
                }
                Place::InitialPreferences(browser) => {
                    format!(
                        "súbor initial_preferences vedľa programu {}",
                        browser.name()
                    )
                }
                _ => return None,
            }
        }
        Operation::Registry(registry) | Operation::Policy(registry) => {
            let hive = hive(registry.hive);
            let (kind, data) = match &registry.data {
                RegistryData::Dword(number) => ("REG_DWORD", number.to_string()),
                RegistryData::Qword(number) => ("REG_QWORD", number.to_string()),
                RegistryData::String(text) => ("REG_SZ", quoted(text)),
                RegistryData::ExpandString(text) => ("REG_EXPAND_SZ", quoted(text)),
            };
            let (key, value) = (&registry.key, &registry.value);
            format!(r"{hive}\{key}\{value} = {data} ({kind})")
        }
        Operation::Service(service) => format!("služba {}", service.name),
        Operation::Power(power) => format!("napájanie {} / {}", power.subgroup, power.setting),
        Operation::TimeZone(zone) => format!("časové pásmo {}", zone.id),
        Operation::SoundScheme(_) => r"zvuky v HKCU\AppEvents\Schemes".to_owned(),
        Operation::NetworkLogin(_) => "Správca poverení: heslo k serveru".to_owned(),
        Operation::NetworkDrive(_) => r"HKCU\Network\<písmeno>".to_owned(),
        Operation::BackgroundApp(app) => {
            let key =
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications";
            format!(r"{key}\{}\DisabledByUser = 1 (REG_DWORD)", app.package)
        }
        Operation::Startup(StartupOperation { item, .. }) => {
            let source = item.source();
            let (hive, key) = (hive(source.hive()), source.notes());
            format!(r"{hive}\{key}\{} (REG_BINARY)", short(item.name()))
        }
        Operation::Special(SpecialOperation::RestorePoint) => {
            "bod obnovenia systému na disku s Windows".to_owned()
        }
        Operation::Special(SpecialOperation::Smb1Removal) => {
            format!("súčasť Windows {}", Part::Protocol.name())
        }
        Operation::SystemParameter(_)
        | Operation::Explorer(_)
        | Operation::StickyKeysShortcut(_)
        | Operation::Text(_)
        | Operation::Browser(_)
        | Operation::Special(SpecialOperation::SystemProtection) => return None,
    })
}

fn hive(hive: Hive) -> &'static str {
    match hive {
        Hive::LocalMachine => "HKLM",
        Hive::CurrentUser => "HKCU",
    }
}

/// Odkiaľ sú slová pre človeka: z katalógu a od Windows. Čo nepozná ani jeden, to sa ukáže tak, ako
/// to je v počítači.
#[derive(Clone, Copy)]
pub struct Words<'a> {
    /// Nastavenia, ktorých miesta sa budú opisovať.
    pub catalog: &'a [Setting],
    /// Počítač, ktorý pozná názvy časových pásem.
    pub system: &'a dyn System,
}

impl Words<'_> {
    /// Opíše rozdiel medzi dvoma stavmi miesta, každú zmenenú časť na jednom riadku, napríklad
    /// „vypnutie obrazovky v sieti: po 5 min → po 15 min“. Rovnaké stavy nemajú žiadny riadok.
    pub fn describe(&self, place: &Place, from: &State, to: &State) -> Vec<String> {
        let differences = self.differences(place, from, to);
        differences.iter().map(ToString::to_string).collect()
    }

    /// To isté ako [`Self::describe`], ale rozdelené na časti.
    pub fn differences(&self, place: &Place, from: &State, to: &State) -> Vec<Difference> {
        let operation = self.operation(place);
        let name = name(place, operation);
        let browser = browsers::at(place);
        let lines = match (from, to) {
            _ if let Some((what, _)) = browser => {
                let mut line = line(&name, from, to, |state| browsers::describe(what, state));
                if let Some(line) = line.as_mut().filter(|line| line.from == line.to) {
                    line.to.push_str(" (iné)");
                }
                [line, None]
            }
            (State::Service(from), State::Service(to)) => [
                line(&format!("{name}, spúšťanie"), from.start, to.start, start),
                line(&format!("{name}, beh"), from.running, to.running, running),
            ],
            (State::Power(from), State::Power(to)) => {
                let unit = Unit::of(place);
                [
                    power_line(&format!("{name} v sieti"), from, to, unit, |v| v.ac),
                    power_line(&format!("{name} na batérii"), from, to, unit, |v| v.dc),
                ]
            }
            (State::TimeZone(from), State::TimeZone(to)) => [
                line(&name, &from.id, &to.id, |id| self.time_zone(id)),
                line(
                    "automatický letný čas",
                    from.automatic_daylight_saving,
                    to.automatic_daylight_saving,
                    switch,
                ),
            ],
            // Bod po vrátení ostáva, o jeho zmiznutí sa preto nehovorí.
            (State::RestorePoint(from), State::RestorePoint(to)) => [
                line(&name, from.on, to.on, protection),
                to.point
                    .filter(|fresh| *fresh)
                    .and_then(|to| line("bod obnovenia", from.point, Some(to), restore_point)),
            ],
            _ => [
                line(&name, from, to, |state| simple(state, operation)),
                None,
            ],
        };
        let private = match place {
            Place::Workgroup | Place::ComputerName | Place::VolumeLabel => Some(Private::Name),
            _ => {
                let words = private_word(place, from).zip(private_word(place, to));
                words.map(|(from, to)| Private::Words(from, to))
            }
        };
        let lines = lines.into_iter().flatten();
        lines.map(|line| Difference { private, ..line }).collect()
    }

    /// Dnešný stav miesta slovami: názov časti a jej hodnota. Čo počítač nemá, to chýba.
    pub fn values(&self, place: &Place, state: &State) -> Vec<(String, String)> {
        let operation = self.operation(place);
        let name = name(place, operation);
        if let Some((what, _)) = browsers::at(place) {
            return vec![(name, browsers::describe(what, state))];
        }
        match state {
            State::Service(service) => {
                let mut values = vec![(
                    format!("{name}, spúšťanie"),
                    start(service.start).to_owned(),
                )];
                if service.running.is_some() {
                    values.push((format!("{name}, beh"), running(service.running).to_owned()));
                }
                values
            }
            State::Power(plans) => {
                let unit = Unit::of(place);
                let ac = plans.values().filter_map(|plan| plan.ac).collect();
                let dc = plans.values().filter_map(|plan| plan.dc).collect();
                [
                    ("v sieti", unit.show_all(ac)),
                    ("na batérii", unit.show_all(dc)),
                ]
                .into_iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(part, value)| (format!("{name} {part}"), value))
                .collect()
            }
            State::TimeZone(zone) => vec![
                (name, self.time_zone(&zone.id)),
                (
                    "automatický letný čas".to_owned(),
                    switch(zone.automatic_daylight_saving).to_owned(),
                ),
            ],
            State::Registry(_)
            | State::Switch(_)
            | State::Name(_)
            | State::Label(_)
            | State::Sounds(_)
            | State::NetworkLogin(_)
            | State::NetworkDrive(_)
            | State::BackgroundApp(_)
            | State::Startup(_)
            | State::RestorePoint(_)
            | State::Smb1(_)
            | State::File(_) => vec![(name, simple(state, operation))],
        }
    }

    /// Ako [`Self::values`], ale zo súkromnej hodnoty povie iba to, či nejaká je. Patrí do súborov,
    /// ktoré môže človek poslať ďalej.
    pub fn public_values(&self, place: &Place, state: &State) -> Vec<(String, String)> {
        let word = match (place, state) {
            (Place::VolumeLabel, State::Label(label)) if label.is_empty() => Some("bez názvu"),
            (Place::Workgroup | Place::ComputerName | Place::VolumeLabel, _) => Some("vlastný"),
            _ => private_word(place, state),
        };
        match word {
            Some(word) => vec![(name(place, self.operation(place)), word.to_owned())],
            None => self.values(place, state),
        }
    }

    fn operation(&self, place: &Place) -> Option<&Operation> {
        let mut operations = self.catalog.iter().flat_map(|setting| &setting.operations);
        operations.find(|operation| operation.place().is_some_and(|p| p.is_same(place)))
    }

    fn time_zone(&self, id: &str) -> String {
        let name = self.system.time_zone_name(id);
        name.map_or_else(|| id.to_owned(), |name| short(&name))
    }
}

/// Čo sa o mieste v sieti alebo o domovskej stránke smie povedať namiesto hodnoty.
fn private_word(place: &Place, state: &State) -> Option<&'static str> {
    match place {
        Place::NetworkLogin(_) | Place::NetworkDrive(_) => Some(network(state)),
        _ => {
            let (what, _) = browsers::at(place)?;
            (what == Named::Homepage).then(|| browsers::private(state))
        }
    }
}

/// Porovnávajú sa samotné stavy, nie slová, takže sa žiadna zmena nestratí.
fn line<T: PartialEq + Copy, S: Into<String>>(
    name: &str,
    from: T,
    to: T,
    show: impl Fn(T) -> S,
) -> Option<Difference> {
    (from != to).then(|| Difference {
        name: name.to_owned(),
        from: show(from).into(),
        to: show(to).into(),
        private: None,
    })
}

/// Názov miesta pre človeka. Pri registri a službe ho pozná iba katalóg.
pub(crate) fn name(place: &Place, operation: Option<&Operation>) -> String {
    if let Some((what, browser)) = browsers::at(place) {
        let within = browser.within();
        return match (what, place) {
            (Named::Links, _) => format!("odkazy {within}"),
            (_, Place::InitialPreferences(_)) => {
                format!("domovská stránka {within} pri prvom otvorení")
            }
            _ => format!("domovská stránka {within}"),
        };
    }
    let known = match place {
        Place::Registry { value, .. } => match operation {
            Some(Operation::Registry(registry) | Operation::Policy(registry)) => &registry.label,
            _ => value,
        },
        Place::Service(name) => {
            let label = match operation {
                Some(Operation::Service(service)) => &service.label,
                _ => name,
            };
            return format!("služba {label}");
        }
        Place::Power { setting, .. } => match known_power(setting) {
            Some((name, _)) => name,
            None => return format!("napájanie {setting}"),
        },
        Place::TimeZone => "časové pásmo",
        Place::SystemParameter(effect) => match effect {
            VisualEffect::WindowAnimation => "pohyb okna pri minimalizácii",
            VisualEffect::ClientAreaAnimation => "pohyb prvkov v oknách",
            VisualEffect::MenuAnimation => "pohyb ponúk",
            VisualEffect::MenuFade => "prelínanie ponúk",
            VisualEffect::ComboBoxAnimation => "pohyb rozbaľovacích polí",
            VisualEffect::ListBoxSmoothScrolling => "plynulé posúvanie zoznamov",
            VisualEffect::SelectionFade => "miznutie vybranej položky",
            VisualEffect::TooltipAnimation => "pohyb bublín s nápovedou",
            VisualEffect::CursorShadow => "tieň ukazovateľa myši",
            VisualEffect::DropShadow => "tieň okien",
            VisualEffect::DragFullWindows => "obsah okna pri ťahaní",
        },
        Place::Explorer(ExplorerOption::ShowFileExtensions) => "prípony súborov",
        Place::Sounds => "zvuky Windows",
        Place::StickyKeysShortcut => "zapnutie Lepkavých klávesov cez 5× Shift",
        Place::Workgroup => "pracovná skupina",
        Place::ComputerName => "názov počítača",
        Place::VolumeLabel => "názov disku s Windows",
        Place::NetworkLogin(_) => "údaje k serveru",
        Place::NetworkDrive(letter) => return format!("disk {}", char::from(*letter)),
        Place::BackgroundApp(package) => {
            let label = match operation {
                Some(Operation::BackgroundApp(app)) => &app.label,
                _ => package,
            };
            return format!("{label} na pozadí");
        }
        Place::Startup(_) => "spustenie po prihlásení",
        Place::RestorePoint => "ochrana disku s Windows",
        Place::Smb1 => "protokol SMB 1",
        // Vybavené hore, sem sa nedostane.
        Place::InitialPreferences(browser) => browser.name(),
    };
    known.to_owned()
}

/// Čo znamená číslo pri napájaní.
#[derive(Clone, Copy)]
enum Unit {
    /// Sekundy nečinnosti, nula je nikdy.
    Seconds,
    /// Čo sa má stať po zatvorení veka alebo stlačení tlačidla.
    Action,
    /// Koľko sa šetrí: tieto slová od nuly.
    Saving(&'static [&'static str]),
    /// ZORA nastavenie nepozná.
    Number,
}

impl Unit {
    fn of(place: &Place) -> Self {
        match place {
            Place::Power { setting, .. } => {
                known_power(setting).map_or(Self::Number, |(_, unit)| unit)
            }
            _ => Self::Number,
        }
    }

    /// Hodnoty všetkých plánov spolu; rôzne sú oddelené lomkou.
    fn show_all(self, values: BTreeSet<u32>) -> String {
        let texts: Vec<String> = values.into_iter().map(|value| self.show(value)).collect();
        texts.join(" / ")
    }

    fn show(self, value: u32) -> String {
        match (self, value) {
            (Self::Seconds, 0) => "nikdy".to_owned(),
            (Self::Seconds, n) if n.is_multiple_of(3600) => format!("po {} h", n / 3600),
            (Self::Seconds, n) if n.is_multiple_of(60) => format!("po {} min", n / 60),
            (Self::Seconds, n) => format!("po {n} s"),
            (Self::Action, 0) => "nič".to_owned(),
            (Self::Action, 1) => "uspať".to_owned(),
            (Self::Action, 2) => "hibernovať".to_owned(),
            (Self::Action, 3) => "vypnúť".to_owned(),
            (Self::Saving(words), n) => {
                let word = words.get(n as usize);
                word.map_or_else(|| n.to_string(), |word| (*word).to_owned())
            }
            (Self::Action | Self::Number, n) => n.to_string(),
        }
    }
}

/// Názov a jednotka nastavení napájania, ktoré používa katalóg.
fn known_power(setting: &str) -> Option<(&'static str, Unit)> {
    Some(match setting {
        "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e" => ("vypnutie obrazovky", Unit::Seconds),
        "29f6c1db-86da-48c5-9fdb-f2b67b1f44da" => ("spánok", Unit::Seconds),
        "7bc4a2f9-d8fc-4469-b07b-33eb785aaca0" => {
            ("spánok po prebudení bez obsluhy", Unit::Seconds)
        }
        "5ca83367-6e45-459f-a27b-476b1d01c936" => ("zatvorenie veka", Unit::Action),
        "7648efa3-dd9c-4e3e-b566-50f929386280" => ("tlačidlo napájania", Unit::Action),
        "12bbebe6-58d6-4636-95bb-3217ef867c1a" => (
            "úspora Wi-Fi",
            Unit::Saving(&["žiadna, plný výkon", "malá", "stredná", "najväčšia"]),
        ),
        "48e6b7a6-50f5-4782-a5d4-53bb8f07e226" => (
            "uspávanie zariadení USB",
            Unit::Saving(&["vypnuté", "zapnuté"]),
        ),
        "ee12f906-d277-404b-b6da-e5fa1a576df5" => (
            "úspora PCI Express",
            Unit::Saving(&["žiadna", "mierna", "najväčšia"]),
        ),
        _ => return None,
    })
}

/// Zmena vo všetkých plánoch spolu.
fn power_line(
    name: &str,
    from: &BTreeMap<String, PowerValues>,
    to: &BTreeMap<String, PowerValues>,
    unit: Unit,
    value: impl Fn(&PowerValues) -> Option<u32>,
) -> Option<Difference> {
    let changed: Vec<(u32, u32)> = from
        .iter()
        .filter_map(|(plan, from)| Some((value(from)?, value(to.get(plan)?)?)))
        .filter(|(from, to)| from != to)
        .collect();
    (!changed.is_empty()).then(|| Difference {
        name: name.to_owned(),
        from: unit.show_all(changed.iter().map(|(from, _)| *from).collect()),
        to: unit.show_all(changed.iter().map(|(_, to)| *to).collect()),
        private: None,
    })
}

fn simple(state: &State, operation: Option<&Operation>) -> String {
    match state {
        State::Registry(data) => registry(data.as_ref(), operation),
        State::Switch(enabled) => switch(*enabled).to_owned(),
        State::Name(name) => short(&name.0),
        State::Label(label) if label.is_empty() => "bez názvu".to_owned(),
        State::Label(label) => short(label),
        State::Sounds(sounds) => sounds.name().to_owned(),
        State::NetworkLogin(Some(login)) if login.by_zora => {
            format!("zapamätané, meno {}", login.user)
        }
        State::NetworkLogin(Some(login)) => format!("zapamätané mimo ZORY, meno {}", login.user),
        State::NetworkDrive(Some(now)) if now.remembered => now.path.to_string(),
        State::NetworkDrive(Some(now)) => format!("{} iba do odhlásenia", now.path),
        State::NetworkLogin(None) | State::NetworkDrive(None) => network(state).to_owned(),
        State::BackgroundApp(now) => background(*now).to_owned(),
        State::Startup(mark) => switch(mark.is_on()).to_owned(),
        State::RestorePoint(now) => protection(now.on).to_owned(),
        State::Smb1(parts) => parts.describe(),
        // Sem sa dostane iba stav, ktorý k miestu nepatrí.
        State::Service(_) | State::Power(_) | State::TimeZone(_) | State::File(_) => {
            "iný údaj".to_owned()
        }
    }
}

/// Stav siete bez mena, servera a cesty.
fn network(state: &State) -> &'static str {
    match state {
        State::NetworkLogin(None) => "nezapamätané",
        State::NetworkLogin(Some(login)) if login.by_zora => "zapamätané",
        State::NetworkLogin(Some(_)) => "zapamätané mimo ZORY",
        State::NetworkDrive(None) => "nepripojený",
        State::NetworkDrive(Some(now)) if now.remembered => "sieťový adresár",
        State::NetworkDrive(Some(_)) => "sieťový adresár iba do odhlásenia",
        _ => "iný údaj",
    }
}

/// Význam údaja podľa katalógu, inak údaj sám.
fn registry(data: Option<&RegistryData>, operation: Option<&Operation>) -> String {
    if let Some(Operation::Registry(registry) | Operation::Policy(registry)) = operation {
        let Some(data) = data else {
            return registry.unset.clone();
        };
        if let Some(word) = registry.states.iter().find(|word| word.data == *data) {
            return word.text.clone();
        }
    }
    match data {
        None => "nenastavené".to_owned(),
        Some(RegistryData::Dword(number)) => number.to_string(),
        Some(RegistryData::Qword(number)) => number.to_string(),
        Some(RegistryData::String(text) | RegistryData::ExpandString(text)) => quoted(text),
    }
}

fn quoted(text: &str) -> String {
    format!("„{}“", short(text))
}

/// Text z registra môže byť dlhý alebo obsahovať riadiace znaky, ktoré by rozbili výpis.
fn short(text: &str) -> String {
    let printable = |c: char| if c.is_control() { ' ' } else { c };
    let mut short: String = text.chars().take(80).map(printable).collect();
    if text.chars().nth(80).is_some() {
        short.push('…');
    }
    short
}

/// V Nastaveniach je to Nikdy, Optimalizované pre napájanie a Vždy.
fn background(now: Background) -> &'static str {
    match now.mode() {
        Mode::Never => "nikdy",
        Mode::Optimized => "úsporne",
        Mode::Always => "vždy",
    }
}

fn protection(on: bool) -> &'static str {
    if on { "zapnutá" } else { "vypnutá" }
}

fn restore_point(fresh: Option<bool>) -> &'static str {
    match fresh {
        Some(true) => "nový",
        Some(false) => "za posledných 24 hodín žiadny",
        None => "zistí sa s právami správcu",
    }
}

fn switch(enabled: bool) -> &'static str {
    if enabled { "zapnuté" } else { "vypnuté" }
}

fn start(start: ServiceStart) -> &'static str {
    match start {
        ServiceStart::Automatic => "automaticky",
        ServiceStart::AutomaticDelayed => "automaticky, oneskorene",
        ServiceStart::Manual => "ručne",
        ServiceStart::Disabled => "zakázané",
    }
}

fn running(running: Option<bool>) -> &'static str {
    match running {
        Some(true) => "beží",
        Some(false) => "zastavená",
        None => "nesleduje sa",
    }
}
