//! Miesto v systéme a jeho stav. Obe idú aj do záznamu vrátenia.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::catalog::{
    ExplorerOption, Hive, Operation, RegistryData, ServiceStart, SoundScheme, VisualEffect,
    is_guid, is_time_zone_id,
};
use crate::names::{Name, Named, may_be_label};
use crate::sounds::Sounds;

/// Najdlhší text z registra, ktorý ZORA uloží do záznamu (v bajtoch).
const MAX_REGISTRY_TEXT: usize = 32 * 1024;

/// Čo sa číta a mení, bez toho, na akú hodnotu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Place {
    /// Hodnota registra.
    Registry {
        /// Koreň.
        hive: Hive,
        /// Kľúč bez koreňa.
        key: String,
        /// Názov hodnoty.
        value: String,
    },
    /// Služba s týmto názvom.
    Service(String),
    /// Nastavenie napájania vo všetkých plánoch.
    Power {
        /// GUID skupiny.
        subgroup: String,
        /// GUID nastavenia.
        setting: String,
    },
    /// Časové pásmo.
    TimeZone,
    /// Vizuálny efekt.
    SystemParameter(VisualEffect),
    /// Voľba Prieskumníka.
    Explorer(ExplorerOption),
    /// Zvuky udalostí Windows a programov.
    Sounds,
    /// Skratka 5× Shift, ktorá zapína Lepkavé klávesy.
    StickyKeysShortcut,
    /// Pracovná skupina.
    Workgroup,
    /// Názov počítača, ktorý platí po najbližšom reštarte.
    ComputerName,
    /// Názov disku, na ktorom je Windows. Ktorý to je, zistí vždy až `zora-win`.
    VolumeLabel,
}

impl Place {
    /// Či ide o to isté miesto. Windows v názvoch nerozlišuje veľké a malé písmená.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Registry { hive, key, value },
                Self::Registry {
                    hive: other_hive,
                    key: other_key,
                    value: other_value,
                },
            ) => {
                hive == other_hive
                    && key.eq_ignore_ascii_case(other_key)
                    && value.eq_ignore_ascii_case(other_value)
            }
            (Self::Service(name), Self::Service(other)) => name.eq_ignore_ascii_case(other),
            _ => self == other,
        }
    }
}

/// Stav jedného miesta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Údaj v registri; `None` znamená, že hodnota neexistuje.
    Registry(Option<RegistryData>),
    /// Služba.
    Service(ServiceState),
    /// Hodnoty napájania podľa GUID plánu.
    Power(BTreeMap<String, PowerValues>),
    /// Časové pásmo.
    TimeZone(TimeZoneState),
    /// Zapnuté alebo vypnuté (vizuálny efekt, voľba Prieskumníka, skratka klávesnice).
    Switch(bool),
    /// Názov počítača alebo pracovnej skupiny.
    Name(Name),
    /// Názov disku; prázdny znamená disk bez názvu. Veľkosť písmen v ňom rozhoduje.
    Label(String),
    /// Zvuková schéma a zvuky udalostí.
    Sounds(Sounds),
}

/// Stav služby.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceState {
    /// Spôsob spúšťania.
    pub start: ServiceStart,
    /// Či beží. `None`: beh sa nesleduje ani nemení.
    #[serde(deserialize_with = "required")]
    pub running: Option<bool>,
}

/// Hodnoty jedného plánu napájania.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerValues {
    /// V sieti. `None`: nesleduje sa ani nemení.
    #[serde(deserialize_with = "required")]
    pub ac: Option<u32>,
    /// Na batérii. `None`: nesleduje sa ani nemení, alebo počítač batériu nemá.
    #[serde(deserialize_with = "required")]
    pub dc: Option<u32>,
}

/// Časové pásmo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeZoneState {
    /// Označenie pásma vo Windows.
    pub id: String,
    /// Či sa hodiny samy posúvajú na letný čas.
    pub automatic_daylight_saving: bool,
}

/// `serde` by chýbajúce pole typu `Option` potichu doplnil ako `None`; v zázname je to chyba.
pub(crate) fn required<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

impl State {
    /// Ponechá iba tie časti, ktoré má aj `shape`: rovnaké plány napájania a v nich iba sledované
    /// hodnoty. Vďaka tomu sa porovnáva a zapisuje len to, čo nastavenie naozaj mení.
    pub(crate) fn limited_to(mut self, shape: &Self) -> Self {
        match (&mut self, shape) {
            (Self::Service(service), Self::Service(shape)) if shape.running.is_none() => {
                service.running = None;
            }
            (Self::Power(plans), Self::Power(shape)) => plans.retain(|plan, values| {
                let Some(shape) = shape.get(plan) else {
                    return false;
                };
                values.ac = shape.ac.and(values.ac);
                values.dc = shape.dc.and(values.dc);
                true
            }),
            (Self::Sounds(sounds), Self::Sounds(shape)) => sounds.retain(shape),
            _ => {}
        }
        self
    }

    /// Či je každá časť stavu buď ako `original`, alebo ako `applied`, teda nikto iný do nej
    /// nezasiahol. Zmes oboch vznikne, keď počítač spadne uprostred zápisu.
    pub(crate) fn is_made_of(&self, original: &Self, applied: &Self) -> bool {
        match (self, original, applied) {
            (Self::Power(now), Self::Power(original), Self::Power(applied)) => {
                now.iter().all(|(plan, now)| {
                    let (original, applied) = (original.get(plan), applied.get(plan));
                    [original, applied].iter().flatten().any(|v| v.ac == now.ac)
                        && [original, applied].iter().flatten().any(|v| v.dc == now.dc)
                })
            }
            (Self::Service(now), Self::Service(original), Self::Service(applied)) => {
                [original.start, applied.start].contains(&now.start)
                    && [original.running, applied.running].contains(&now.running)
            }
            (Self::Sounds(now), Self::Sounds(original), Self::Sounds(applied)) => {
                now.is_made_of(original, applied)
            }
            _ => self == original || self == applied,
        }
    }

    /// Či v stave nie je nič, čo by sa dalo meniť (napríklad hodnota pre batériu bez batérie).
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Power(plans) => plans.values().all(|v| v.ac.is_none() && v.dc.is_none()),
            _ => false,
        }
    }

    /// Či majú údaje prípustný tvar. Platí rovnako pre prečítaný stav aj pre záznam, takže čo
    /// ZORA uloží, to neskôr pri vrátení aj prijme.
    fn is_well_formed(&self) -> bool {
        match self {
            Self::Registry(Some(RegistryData::String(text) | RegistryData::ExpandString(text))) => {
                text.len() <= MAX_REGISTRY_TEXT && !text.contains('\0')
            }
            Self::Power(plans) => plans.keys().all(|plan| is_guid(plan)),
            Self::TimeZone(zone) => is_time_zone_id(&zone.id),
            Self::Sounds(sounds) => sounds.is_well_formed(),
            Self::Label(label) => may_be_label(label),
            Self::Registry(_) | Self::Service(_) | Self::Switch(_) | Self::Name(_) => true,
        }
    }
}

impl Operation {
    /// Miesto, ktoré operácia mení. Zvláštny úkon bez vlastného kódu žiadne nemá.
    pub fn place(&self) -> Option<Place> {
        Some(match self {
            Self::Registry(registry) | Self::Policy(registry) => Place::Registry {
                hive: registry.hive,
                key: registry.key.clone(),
                value: registry.value.clone(),
            },
            Self::Service(service) => Place::Service(service.name.clone()),
            Self::Power(power) => Place::Power {
                subgroup: power.subgroup.clone(),
                setting: power.setting.clone(),
            },
            Self::TimeZone(_) => Place::TimeZone,
            Self::SystemParameter(parameter) => Place::SystemParameter(parameter.effect),
            Self::Explorer(explorer) => Place::Explorer(explorer.option),
            Self::SoundScheme(_) => Place::Sounds,
            Self::StickyKeysShortcut(_) => Place::StickyKeysShortcut,
            Self::Text(field) => field.name.place(),
            Self::Special(_) => return None,
        })
    }

    /// Stav po nastavení, ak je dnes `now`. `None`, keď `now` k operácii nepatrí alebo má iný typ
    /// či tvar údaja – potom by sa pôvodný stav nedal spoľahlivo vrátiť.
    pub(crate) fn goal(&self, now: &State) -> Option<State> {
        if !now.is_well_formed() {
            return None;
        }
        Some(match (self, now) {
            (Self::Registry(registry) | Self::Policy(registry), State::Registry(data))
                if data.as_ref().is_none_or(|d| d.same_type(&registry.data)) =>
            {
                State::Registry(Some(registry.data.clone()))
            }
            (Self::Service(service), State::Service(_)) => State::Service(ServiceState {
                start: service.start,
                running: service.stop.then_some(false),
            }),
            (Self::Power(power), State::Power(plans)) => {
                let goal = |now: &PowerValues| PowerValues {
                    ac: now.ac.and(power.ac),
                    dc: now.dc.and(power.dc),
                };
                State::Power(plans.iter().map(|(p, v)| (p.clone(), goal(v))).collect())
            }
            (Self::TimeZone(zone), State::TimeZone(_)) => State::TimeZone(TimeZoneState {
                id: zone.id.clone(),
                automatic_daylight_saving: true,
            }),
            (Self::SystemParameter(parameter), State::Switch(_)) => {
                State::Switch(parameter.enabled)
            }
            (Self::Explorer(explorer), State::Switch(_)) => State::Switch(explorer.enabled),
            (Self::StickyKeysShortcut(enabled), State::Switch(_)) => State::Switch(*enabled),
            (Self::SoundScheme(SoundScheme::None), State::Sounds(now)) => {
                State::Sounds(now.silenced())
            }
            // Bez textu ostáva dnešný názov.
            (Self::Text(field), State::Name(now)) if field.name.may_exist(now) => {
                State::Name(field.text.clone().map_or_else(|| now.clone(), Name))
            }
            (Self::Text(field), State::Label(now)) if field.name == Named::Volume => {
                State::Label(field.text.clone().unwrap_or_else(|| now.clone()))
            }
            _ => return None,
        })
    }

    /// Či mohla ZORA nastaviť práve tento stav, nech je už katalóg iný. Názov musí spĺňať pravidlá
    /// pre nový text a zmazať hodnotu registra ZORA nevie.
    pub(crate) fn may_have_set(&self, applied: &State) -> bool {
        self.goal(applied).is_some()
            && match (self, applied) {
                (Self::Text(field), State::Name(Name(name)) | State::Label(name)) => {
                    field.name.check(name).is_ok()
                }
                (_, State::Sounds(sounds)) => sounds.is_silenced(),
                _ => *applied != State::Registry(None),
            }
    }
}

impl RegistryData {
    pub(crate) fn same_type(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}
