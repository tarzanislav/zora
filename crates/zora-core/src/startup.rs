//! Programy, ktoré sa po prihlásení spúšťajú samy: kde sú, či sú zapnuté a čo s nimi.
//!
//! V katalógu byť nemôžu, každý počítač má iné. Voľbu preto vyrobí [`Program::setting`] z položky,
//! ktorú tá časť programu, čo ju bude meniť, sama našla a posúdila. Z holého označenia vznikne iba
//! voľba, ktorá sa dá vrátiť, nie však vykonať ([`Item::setting`]).
//!
//! Položka ani jej súbor sa nemažú. Mení sa iba poznámka Windows, ktorú píše aj Správca úloh, takže
//! človek vie položku zapnúť aj tam.

mod command;
mod judge;

use std::borrow::Cow;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::catalog::{
    Edition, FIRST_WINDOWS_11_BUILD, Hive, Operation, Restart, Scope, Setting, StartupOperation,
};
use crate::drive::is_hidden;

pub use command::{expand, shortcut};
pub use judge::Verdict;

/// Najdlhší názov položky v znakoch UTF-16. Skutočné majú niekoľko desiatok.
const MAX_NAME: usize = 255;
/// Rok 1970 počítaný od roku 1601, v stovkách nanosekúnd.
const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Miesto, z ktorého Windows po prihlásení spúšťa programy. Iné ZORA nemení: `RunOnce` dokončuje
/// inštalácie a naplánované úlohy nie sú programy po štarte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `Run` prihláseného konta.
    Account,
    /// Priečinok Po spustení prihláseného konta.
    AccountFolder,
    /// `Run` počítača.
    Computer,
    /// `Run` počítača pre 32-bitové programy.
    Computer32,
    /// Spoločný priečinok Po spustení.
    ComputerFolder,
}

impl Source {
    /// Všetky miesta.
    pub const ALL: [Self; 5] = [
        Self::Account,
        Self::AccountFolder,
        Self::Computer,
        Self::Computer32,
        Self::ComputerFolder,
    ];

    /// Začiatok označenia položky. Dvojbodku za ním označenie z katalógu mať nemôže.
    fn code(self) -> &'static str {
        match self {
            Self::Account => "konto.run",
            Self::AccountFolder => "konto.priecinok",
            Self::Computer => "pocitac.run",
            Self::Computer32 => "pocitac.run32",
            Self::ComputerFolder => "pocitac.priecinok",
        }
    }

    /// Koho sa položky týkajú, a teda ktorá časť programu ich mení.
    pub fn scope(self) -> Scope {
        match self {
            Self::Account | Self::AccountFolder => Scope::Account,
            Self::Computer | Self::Computer32 | Self::ComputerFolder => Scope::Computer,
        }
    }

    /// Koreň registra, v ktorom sú položky aj poznámky o nich.
    pub fn hive(self) -> Hive {
        match self.scope() {
            Scope::Account => Hive::CurrentUser,
            Scope::Computer => Hive::LocalMachine,
        }
    }

    /// Kľúč s položkami; priečinok žiadny nemá.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Account | Self::Computer => {
                Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run")
            }
            Self::Computer32 => Some(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
            Self::AccountFolder | Self::ComputerFolder => None,
        }
    }

    /// Kľúč, v ktorom si Windows značí, čo je vypnuté.
    pub fn notes(self) -> &'static str {
        match self {
            Self::Account | Self::Computer => {
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
            }
            Self::Computer32 => {
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
            }
            Self::AccountFolder | Self::ComputerFolder => {
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
            }
        }
    }
}

/// Jedna položka: miesto a jej názov, v priečinku názov súboru. Ako text je to jej označenie,
/// napríklad `konto.run:Program`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Item {
    source: Source,
    name: String,
}

impl Item {
    /// Položka s takým názvom. Prázdny, pridlhý alebo taký, ktorý vyzerá inak, než aký je, ZORA
    /// neprijme a položku nemení. Lomky neprekážajú: z názvu sa nikdy neskladá cesta.
    pub fn new(source: Source, name: &str) -> Option<Self> {
        let hidden = |c| is_hidden(c) || c == char::REPLACEMENT_CHARACTER;
        let good = (1..=MAX_NAME).contains(&name.encode_utf16().count())
            && !name.contains(hidden)
            && name.trim() == name;
        good.then(|| Self {
            source,
            name: name.to_owned(),
        })
    }

    /// Položka podľa označenia.
    pub fn parse(id: &str) -> Option<Self> {
        let (code, name) = id.split_once(':')?;
        let source = Source::ALL.into_iter().find(|own| own.code() == code)?;
        Self::new(source, name)
    }

    /// Miesto.
    pub fn source(&self) -> Source {
        self.source
    }

    /// Názov hodnoty v registri alebo súboru v priečinku.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Voľba z položky, o ktorej sa vie iba označenie: zo záznamu alebo z profilu iného počítača.
    /// Dá sa vrátiť, ale nie vykonať.
    pub fn setting(&self) -> Setting {
        self.make_setting(
            self.name.clone(),
            "Program, ktorý sa spúšťal sám po prihlásení.".to_owned(),
            Some("po prihlásení sa tu taký program nespúšťa"),
        )
    }

    fn make_setting(
        &self,
        name: String,
        description: String,
        guard: Option<&'static str>,
    ) -> Setting {
        let everyone = match self.source.scope() {
            Scope::Account => "",
            Scope::Computer => " Platí to pre všetky kontá v počítači.",
        };
        let side_effect = match guard {
            Some(_) => {
                "ZORA ho nevypne. Kto to naozaj potrebuje, urobí to v Správcovi úloh.".to_owned()
            }
            None => format!(
                "Kým program neotvoríš, nič nehlási ani nerobí na pozadí. Znova ho zapneš aj \
                 v Správcovi úloh.{everyone}"
            ),
        };
        Setting {
            id: self.to_string(),
            group: String::new(),
            recommended: false,
            name,
            description,
            side_effect,
            restart: Restart::NextSignIn,
            scope: self.source.scope(),
            editions: Edition::ALL.to_vec(),
            min_build: FIRST_WINDOWS_11_BUILD,
            sources: Vec::new(),
            documented: false,
            reversible: true,
            weakens_security: false,
            excludes: Vec::new(),
            operations: vec![Operation::Startup(StartupOperation {
                item: self.clone(),
                guard,
            })],
        }
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.source.code(), self.name)
    }
}

impl From<Item> for String {
    fn from(item: Item) -> Self {
        item.to_string()
    }
}

impl TryFrom<String> for Item {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::parse(&id).ok_or("označenie programu po štarte nemá správny tvar")
    }
}

/// Nájde voľbu v katalógu. Program po štarte, ktorý v ňom nie je, dostane voľbu, ktorá sa dá iba
/// vrátiť.
pub fn find<'a>(catalog: &'a [Setting], id: &str) -> Option<Cow<'a, Setting>> {
    let known = catalog.iter().find(|setting| setting.id == id);
    let item = || Item::parse(id).map(|item| Cow::Owned(item.setting()));
    known.map(Cow::Borrowed).or_else(item)
}

/// Poznámka Windows, či sa položka spúšťa: dvanásť bajtov, alebo nič. Nepárny prvý bajt znamená
/// vypnutú, ostatné sú čas vypnutia.
///
/// Dve poznámky sú rovnaké, keď znamenajú to isté. Správca úloh ich totiž prepíše už otvorením, nič
/// sa tým však nezmení.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Mark(Option<[u8; 12]>);

impl PartialEq for Mark {
    fn eq(&self, other: &Self) -> bool {
        self.is_on() == other.is_on()
    }
}

impl Eq for Mark {}

impl Mark {
    /// Poznámka z registra; inú dĺžku ZORA nepozná.
    pub fn read(bytes: Option<&[u8]>) -> Option<Self> {
        match bytes {
            None => Some(Self(None)),
            Some(bytes) => Some(Self(Some(bytes.try_into().ok()?))),
        }
    }

    /// Čo sa zapíše do registra; `None` znamená hodnotu zmazať.
    pub fn bytes(&self) -> Option<&[u8]> {
        self.0.as_ref().map(<[u8; 12]>::as_slice)
    }

    /// Či sa položka spúšťa. Bez poznámky áno.
    pub fn is_on(&self) -> bool {
        self.0.is_none_or(|[first, ..]| first & 1 == 0)
    }

    /// Vypnuté teraz, rovnako ako to zapíše Správca úloh.
    pub(crate) fn off() -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let ticks = now.map_or(0, |now| (now.as_nanos() / 100) as u64);
        let mut bytes = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        bytes[4..].copy_from_slice(&ticks.saturating_add(UNIX_EPOCH_TICKS).to_le_bytes());
        Self(Some(bytes))
    }
}

/// Čo sa v počítači našlo.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Položky, s ktorými ZORA vie pracovať.
    pub programs: Vec<Program>,
    /// Koľko má taký názov, že ich ZORA nemení, pozri [`Item::new`].
    pub strange: usize,
}

/// Katalóg doplnený o voľby pre nájdené programy.
pub fn with_programs(catalog: &[Setting], programs: &[Program]) -> Vec<Setting> {
    let programs = programs.iter().map(Program::setting);
    catalog.iter().cloned().chain(programs).collect()
}

/// Položka, ktorá na počítači je, a čo sa o nej zistilo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Miesto a názov.
    pub item: Item,
    /// Či sa spúšťa.
    pub on: bool,
    /// Príkaz z registra alebo cieľ odkazu, premenné prostredia sú už nahradené.
    pub command: String,
    /// Či je súbor v priečinku, kam zapíše iba správca.
    pub installed: bool,
    /// Názov z údajov súboru. Môže si ho vymyslieť ktokoľvek.
    pub title: Option<String>,
    /// Vydavateľ z údajov súboru, tiež bez záruky.
    pub maker: Option<String>,
}

impl Program {
    /// Názov pre človeka.
    pub fn name(&self) -> String {
        let name = self.item.name();
        let own = match self.item.source() {
            Source::AccountFolder | Source::ComputerFolder => {
                name.rsplit_once('.').map_or(name, |(stem, _)| stem)
            }
            _ => name,
        };
        if self.is_windows_security() {
            return "Zabezpečenie Windows".to_owned();
        }
        // Nástroj Windows by svojím názvom zakryl, čo sa ním naozaj spúšťa.
        let title = self.title.clone().filter(|_| !self.is_tool());
        title.unwrap_or_else(|| own.to_owned())
    }

    /// Súbor, ktorý sa spúšťa. Prázdny text znamená, že sa z príkazu zistiť nedá.
    pub fn file(&self) -> String {
        command::target(&self.command).path
    }

    /// Voľba, ktorá položku vypne, alebo povie, prečo to ZORA neurobí.
    pub fn setting(&self) -> Setting {
        let (verdict, why) = self.verdict();
        let after = "Vypnutý program na počítači ostane a otvoríš ho kedykoľvek, iba sa po \
                     prihlásení nespustí sám.";
        let (description, guard) = match verdict {
            Verdict::Guarded => (format!("Ostáva zapnutý, lebo {why}."), Some(why)),
            Verdict::Keep => (format!("Navrhujem ponechať, lebo {why}. {after}"), None),
            Verdict::Disable => (format!("Navrhujem vypnúť, lebo {why}. {after}"), None),
            Verdict::Undecided => (format!("Rozhodni sám: {why}. {after}"), None),
        };
        self.item.make_setting(self.name(), description, guard)
    }
}
