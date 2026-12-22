//! Zrozumiteľný opis zmeny: „z čoho na čo“.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{ExplorerOption, RegistryData, ServiceStart, VisualEffect};
use crate::state::{Place, PowerValues, State};

/// Opíše rozdiel medzi dvoma stavmi miesta, každú zmenenú časť na jednom riadku, napríklad
/// „vypnutie obrazovky v sieti: po 5 min → po 15 min“. Rovnaké stavy nemajú žiadny riadok.
pub fn describe(place: &Place, from: &State, to: &State) -> Vec<String> {
    let name = name(place);
    match (from, to) {
        (State::Service(from), State::Service(to)) => [
            line(
                &format!("{name}, spúšťanie"),
                start(from.start),
                start(to.start),
            ),
            line(
                &format!("{name}, beh"),
                running(from.running),
                running(to.running),
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
        (State::Power(from), State::Power(to)) => {
            let unit = Unit::of(place);
            [
                power_line(&format!("{name} v sieti"), from, to, unit, |v| v.ac),
                power_line(&format!("{name} na batérii"), from, to, unit, |v| v.dc),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        (State::TimeZone(from), State::TimeZone(to)) => [
            line(&name, &from.id, &to.id),
            line(
                "automatický letný čas",
                switch(from.automatic_daylight_saving),
                switch(to.automatic_daylight_saving),
            ),
        ]
        .into_iter()
        .flatten()
        .collect(),
        _ => line(&name, &simple(from), &simple(to))
            .into_iter()
            .collect(),
    }
}

fn line(name: &str, from: &str, to: &str) -> Option<String> {
    (from != to).then(|| format!("{name}: {from} → {to}"))
}

/// Názov miesta pre človeka. Pri registri je to názov hodnoty, celá cesta je v podrobnostiach.
fn name(place: &Place) -> String {
    let known = match place {
        Place::Registry { value, .. } => return value.clone(),
        Place::Service(name) => return format!("služba {name}"),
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
        _ => return None,
    })
}

/// Všetky plány spolu; rôzne hodnoty sú oddelené lomkou.
fn power_line(
    name: &str,
    from: &BTreeMap<String, PowerValues>,
    to: &BTreeMap<String, PowerValues>,
    unit: Unit,
    value: impl Fn(&PowerValues) -> Option<u32>,
) -> Option<String> {
    let changed: Vec<(u32, u32)> = from
        .iter()
        .filter_map(|(plan, from)| Some((value(from)?, value(to.get(plan)?)?)))
        .filter(|(from, to)| from != to)
        .collect();
    let show = |values: BTreeSet<u32>| {
        let texts: Vec<String> = values.into_iter().map(|value| unit.show(value)).collect();
        texts.join(" / ")
    };
    (!changed.is_empty()).then(|| {
        let from = show(changed.iter().map(|(from, _)| *from).collect());
        let to = show(changed.iter().map(|(_, to)| *to).collect());
        format!("{name}: {from} → {to}")
    })
}

fn simple(state: &State) -> String {
    match state {
        State::Registry(None) => "nenastavené".to_owned(),
        State::Registry(Some(RegistryData::Dword(number))) => number.to_string(),
        State::Registry(Some(RegistryData::Qword(number))) => number.to_string(),
        State::Registry(Some(RegistryData::String(text) | RegistryData::ExpandString(text))) => {
            // Text z registra môže byť dlhý alebo obsahovať riadiace znaky, ktoré by rozbili výpis.
            let printable = |c: char| if c.is_control() { ' ' } else { c };
            let mut short: String = text.chars().take(80).map(printable).collect();
            if text.chars().nth(80).is_some() {
                short.push('…');
            }
            format!("„{short}“")
        }
        State::Switch(enabled) => switch(*enabled).to_owned(),
        // Sem sa dostane iba stav, ktorý k miestu nepatrí.
        State::Service(_) | State::Power(_) | State::TimeZone(_) => "iný údaj".to_owned(),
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
