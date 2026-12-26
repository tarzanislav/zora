//! Pravidlá pre názov počítača, pracovnej skupiny a systémového disku. Iné miesto s nimi ZORA nemá: podľa nich povie
//! okno, čo je zle, a podľa nich žiadosť odmietne aj skrytá časť.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::browsers::{self, Browser};
use crate::catalog::{Setting, TextOperation};
use crate::state::{Place, State};
use crate::system::{Reading, System};

/// Najdlhší názov, aký prijme ZORA. Dlhší by Windows v sieti skrátil.
const MAX_NEW: usize = 15;

/// Najdlhší názov disku s NTFS, v jednotkách UTF-16.
const MAX_LABEL: usize = 32;

/// Znaky, ktoré Windows zakazuje v názve počítača a skupiny. Názov disku s nimi síce vie byť, ale
/// nedal by sa použiť ako názov súboru, preto ich ZORA nepustí ani tam.
const FORBIDDEN: &str = "\"/\\[]:|<>+=;,?*";

/// Názvy, ktoré si vyhradil Windows. Viacslovné tu netreba, medzeru pravidlá nepustia.
const RESERVED: &[&str] = &[
    "anonymous",
    "batch",
    "builtin",
    "dialup",
    "interactive",
    "internet",
    "local",
    "localhost",
    "network",
    "null",
    "proxy",
    "restricted",
    "self",
    "server",
    "service",
    "system",
    "users",
    "world",
];

/// Názov v sieti. Windows v ňom nerozlišuje veľké a malé písmená, preto ani porovnanie.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Name(pub String);

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        let upper = |name: &Self| name.0.to_uppercase();
        upper(self) == upper(other)
    }
}

impl Eq for Name {}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Čo sa pomenúva.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Named {
    /// Pracovná skupina.
    Workgroup,
    /// Počítač.
    Computer,
    /// Disk, na ktorom je Windows.
    Volume,
    /// Odkazy v prehliadačoch, pozri [`browsers`].
    Links,
    /// Domovská stránka prehliadačov.
    Homepage,
}

impl Named {
    /// Overí názov, ktorý napísal človek. Chyba je veta pre neho.
    ///
    /// Pravidlo je prísnejšie než vo Windows: iné znaky síce Windows pustí, ale v sieti s inými
    /// počítačmi s nimi bývajú problémy.
    pub fn check(self, text: &str) -> Result<(), String> {
        if self == Self::Volume {
            return check_label(text);
        }
        if self.is_in_browsers() {
            return browsers::check(self, text);
        }
        let length = text.chars().count();
        let allowed = |c: char| {
            c.is_ascii_alphanumeric() || c == '-' || (c == '_' && self == Self::Workgroup)
        };
        let problem = if text.is_empty() {
            "Názov je prázdny."
        } else if text.contains(' ') {
            "Medzera v názve byť nemôže, napíš namiesto nej pomlčku."
        } else if let Some(c) = text.chars().find(|c| !allowed(*c)) {
            return Err(if c.is_alphabetic() {
                format!("Písmeno „{c}“ v názve byť nemôže, píš bez diakritiky.")
            } else if c.is_ascii_graphic() {
                format!("Znak „{c}“ v názve byť nemôže.")
            } else {
                "V názve je znak, ktorý tam byť nemôže.".to_owned()
            });
        } else if length > MAX_NEW {
            return Err(format!(
                "Názov môže mať najviac {MAX_NEW} znakov, tento má {length}."
            ));
        } else if text.starts_with('-') || text.ends_with('-') {
            "Pomlčka nemôže byť na začiatku ani na konci."
        } else if self == Self::Computer && text.bytes().all(|b| b.is_ascii_digit()) {
            "Názov počítača nemôžu tvoriť iba číslice."
        } else if RESERVED.iter().any(|name| name.eq_ignore_ascii_case(text)) {
            "Tento názov si vyhradil Windows, vyber iný."
        } else {
            return Ok(());
        };
        Err(problem.to_owned())
    }

    /// Či taký názov mohol mať počítač ešte pred ZOROU, teda či ho možno vrátiť.
    ///
    /// Windows pustí viac než [`Self::check`], napríklad medzeru v názve skupiny, a taký názov sa
    /// vrátiť musí dať. Zakázané je iba to, čo zakazuje sám Windows; aj dĺžka je jeho hranica. Čo
    /// neprejde, to ZORA ani nezmení, lebo by to nevedela vrátiť.
    pub fn may_exist(self, name: &Name) -> bool {
        let max = match self {
            Self::Workgroup => 15,
            Self::Computer => 63,
            // Stav disku a prehliadačov má vlastný druh.
            Self::Volume | Self::Links | Self::Homepage => return false,
        };
        let text = &name.0;
        (1..=max).contains(&text.encode_utf16().count())
            && text.trim() == text
            && !text.contains(|c: char| c.is_control() || FORBIDDEN.contains(c))
    }

    /// Miesto, ktoré sa mení. Pri prehliadačoch prvé z nich, ostatné majú vlastnú operáciu.
    pub fn place(self) -> Place {
        match self {
            Self::Workgroup => Place::Workgroup,
            Self::Computer => Place::ComputerName,
            Self::Volume => Place::VolumeLabel,
            Self::Links => browsers::place(self, Browser::Chrome),
            Self::Homepage => browsers::place(self, Browser::Firefox),
        }
    }
}

/// Neviditeľné znaky a znaky, ktoré menia smer písma: text by vyzeral inak, než aký je.
pub(crate) fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Pravidlá pre nový názov disku. Diakritika aj medzera v ňom neprekážajú.
fn check_label(text: &str) -> Result<(), String> {
    let length = text.encode_utf16().count();
    let problem = if text.is_empty() {
        "Názov je prázdny."
    } else if text.chars().any(is_invisible) {
        "V názve je znak, ktorý tam byť nemôže."
    } else if text.trim() != text {
        "Medzera nemôže byť na začiatku ani na konci."
    } else if let Some(c) = text.chars().find(|c| FORBIDDEN.contains(*c)) {
        return Err(format!("Znak „{c}“ v názve byť nemôže."));
    } else if length > MAX_LABEL {
        return Err(format!(
            "Názov môže mať najviac {MAX_LABEL} znakov, tento má {length}."
        ));
    } else {
        return Ok(());
    };
    Err(problem.to_owned())
}

/// Či disk mohol mať taký názov ešte pred ZOROU. NTFS pustí čokoľvek, aj prázdny názov.
pub(crate) fn may_be_label(label: &str) -> bool {
    label.encode_utf16().count() <= MAX_LABEL && !label.contains('\0')
}

/// Názov, ktorý je nastavený dnes. `None`, keď sa nedá zistiť alebo ho ZORA meniť nemá.
pub fn current(system: &dyn System, named: Named) -> Option<Name> {
    match system.read(&named.place()) {
        Ok(Reading::Found(State::Name(name))) => Some(name),
        _ => None,
    }
}

/// Názov, pod ktorým počítač ešte beží, hoci je už nastavený iný. Pri voľbe, ktorá názov počítača
/// nemení, a po reštarte `None`.
pub fn before_restart(system: &dyn System, setting: &Setting) -> Option<Name> {
    setting
        .field()
        .filter(|field| field.name == Named::Computer)?;
    let (active, set) = (system.active_name()?, current(system, Named::Computer)?);
    (active != set).then_some(active)
}

/// Či voľba mení názov počítača a nastavený je ten, pod ktorým počítač práve beží. Reštart potom
/// netreba, napríklad keď človek nový názov vrátil skôr, než začal platiť.
pub fn is_active(system: &dyn System, setting: &Setting) -> bool {
    let computer = |field: &&TextOperation| field.name == Named::Computer;
    setting.field().filter(computer).is_some()
        && system.active_name().is_some()
        && before_restart(system, setting).is_none()
}

/// Skupina a počítač sa nesmú volať rovnako. Porovná nový názov vo voľbe s ostatnými novými aj
/// s dnešnými a vráti, čo je zle.
pub fn clash(system: &dyn System, setting: &Setting, others: &[Setting]) -> Option<&'static str> {
    let (field, text) = setting.text()?;
    let (other, problem) = match field.name {
        Named::Workgroup => (
            Named::Computer,
            "Skupina sa nemôže volať rovnako ako počítač.",
        ),
        Named::Computer => (
            Named::Workgroup,
            "Počítač sa nemôže volať rovnako ako pracovná skupina.",
        ),
        Named::Volume | Named::Links | Named::Homepage => return None,
    };
    let new = others.iter().filter_map(Setting::text);
    let new = new.filter(|(field, _)| field.name == other);
    let active = system.active_name().filter(|_| other == Named::Computer);
    new.map(|(_, text)| Name(text.to_owned()))
        .chain(current(system, other))
        .chain(active)
        .any(|name| name.0.to_uppercase() == text.to_uppercase())
        .then_some(problem)
}
