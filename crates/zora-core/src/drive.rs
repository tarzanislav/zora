//! Sieťový adresár ako disk: pravidlá pre písmeno, cestu a meno. Iné miesto s nimi ZORA nemá.
//!
//! Voľba má dva úkony v pevnom poradí. Prvý sa k adresáru zadanými údajmi naozaj pripojí a až potom
//! ich zapamätá, druhý pripojí disk už iba zapamätanými údajmi, tak ako Windows po každom
//! prihlásení. Heslo tu nikde nie je, pozri [`crate::secret`].

use std::fmt;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::catalog::{Operation, Setting};
use crate::secret::Secret;
use crate::state::{Place, State};
use crate::system::{Reading, System};

/// Najdlhšia cesta aj meno. Dlhšiu cestu nevie Prieskumník spoľahlivo otvoriť.
const MAX: usize = 240;
/// Najdlhší názov zdieľaného adresára.
const MAX_SHARE: usize = 80;

/// Znaky, ktoré Windows zakazuje v názve zdieľaného adresára a v mene konta.
const FORBIDDEN: &str = "\"/\\[]:|<>+=;,?*";
/// Znaky, ktoré Windows zakazuje v názve priečinka.
const FORBIDDEN_FOLDER: &str = "\"/\\:|<>?*";

/// Písmeno sieťového disku, D až Z. A a B boli diskety, na C je takmer vždy Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "char", into = "char")]
pub struct Letter(char);

impl Letter {
    /// Všetky písmená, od konca abecedy. Tam sú najčastejšie voľné a ponúka ich tak aj Windows.
    pub fn all() -> impl Iterator<Item = Self> {
        ('D'..='Z').rev().map(Self)
    }
}

impl TryFrom<char> for Letter {
    type Error = &'static str;

    fn try_from(letter: char) -> Result<Self, Self::Error> {
        let mut all = Self::all();
        let found = all.find(|known| known.0 == letter.to_ascii_uppercase());
        found.ok_or("Vyber písmeno od D po Z.")
    }
}

impl From<Letter> for char {
    fn from(letter: Letter) -> Self {
        letter.0
    }
}

impl fmt::Display for Letter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.0)
    }
}

/// Text, v ktorom Windows nerozlišuje veľké a malé písmená.
fn same(a: &str, b: &str) -> bool {
    a.to_uppercase() == b.to_uppercase()
}

/// Riadiaci znak alebo znak, ktorý nevidno a vie obrátiť poradie písmen.
pub(crate) fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Názov servera alebo jeho adresa IPv4.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Server(String);

impl PartialEq for Server {
    fn eq(&self, other: &Self) -> bool {
        same(&self.0, &other.0)
    }
}

impl Eq for Server {}

impl TryFrom<String> for Server {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.contains('@') {
            return Err("Webový adresár (WebDAV) ZORA nepripája.".to_owned());
        }
        let is_letter = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if let Some(c) = text.chars().find(|c| !is_letter(*c) && *c != '.') {
            return Err(wrong_character(c, "názve servera"));
        }
        let mut labels = text.split('.');
        let is_label = |label: &str| {
            (1..=63).contains(&label.len()) && !label.starts_with('-') && !label.ends_with('-')
        };
        if text.len() > MAX || !labels.all(is_label) {
            return Err("Názov servera nie je úplný alebo má nesprávny tvar.".to_owned());
        }
        // Čo sa končí číslom, to Windows číta ako adresu, aj keď nemá štyri časti.
        let last = text.rsplit('.').next().unwrap_or_default();
        if last.bytes().all(|b| b.is_ascii_digit()) && text.parse::<Ipv4Addr>().is_err() {
            return Err("Adresa servera má mať štyri čísla od 0 do 255.".to_owned());
        }
        Ok(Self(text))
    }
}

impl From<Server> for String {
    fn from(server: Server) -> Self {
        server.0
    }
}

impl AsRef<str> for Server {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Cesta v tvare `\\server\adresar`, prípadne aj s podpriečinkom.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SharePath(String);

impl PartialEq for SharePath {
    fn eq(&self, other: &Self) -> bool {
        same(&self.0, &other.0)
    }
}

impl Eq for SharePath {}

impl TryFrom<String> for SharePath {
    type Error = String;

    /// Chyba je veta pre človeka a cesta v nej nie je.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let Some(rest) = text.strip_prefix(r"\\") else {
            return Err(
                r"Cesta sa začína dvoma opačnými lomkami, napríklad \\server\adresar.".to_owned(),
            );
        };
        let mut parts = rest.split('\\');
        let server = parts.next().unwrap_or_default();
        if matches!(server, "." | "?") {
            return Err("Takto sa volajú zariadenia tohto počítača, nie server.".to_owned());
        }
        Server::try_from(server.to_owned())?;
        let share = parts.next().unwrap_or_default();
        check_share(share)?;
        for folder in parts {
            check_folder(folder)?;
        }
        if text.encode_utf16().count() > MAX {
            return Err(format!("Cesta môže mať najviac {MAX} znakov."));
        }
        Ok(Self(text))
    }
}

impl From<SharePath> for String {
    fn from(path: SharePath) -> Self {
        path.0
    }
}

impl fmt::Display for SharePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl SharePath {
    /// Server, na ktorom adresár je.
    pub fn server(&self) -> Server {
        // Prvá časť za lomkami prešla pravidlami už pri vzniku cesty.
        Server(self.parts().next().unwrap_or_default().to_owned())
    }

    /// Server, zdieľaný adresár a podpriečinky.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.trim_start_matches('\\').split('\\')
    }
}

fn wrong_character(c: char, place: &str) -> String {
    if is_hidden(c) || c.is_whitespace() && c != ' ' {
        format!("V {place} je znak, ktorý nevidno. Napíš text ručne.")
    } else if c == '/' {
        r"Namiesto lomky / patrí do cesty opačná \.".to_owned()
    } else if c == ' ' {
        format!("V {place} nemôže byť medzera.")
    } else {
        format!("V {place} nemôže byť „{c}“.")
    }
}

fn check_share(share: &str) -> Result<(), String> {
    if share.trim().is_empty() {
        return Err(r"Za servera patrí ešte zdieľaný adresár: \\server\adresar.".to_owned());
    }
    if let Some(c) = share
        .chars()
        .find(|c| is_hidden(*c) || FORBIDDEN.contains(*c))
    {
        return Err(wrong_character(c, "názve adresára"));
    }
    if share.eq_ignore_ascii_case("DavWWWRoot") {
        return Err("Webový adresár (WebDAV) ZORA nepripája.".to_owned());
    }
    // C$, ADMIN$ a podobné sú pre správcov servera, nie na bežné ukladanie.
    let name = share.strip_suffix('$').unwrap_or_default();
    let special = ["ADMIN", "IPC", "PRINT", "FAX"];
    if name.len() == 1 || special.iter().any(|known| name.eq_ignore_ascii_case(known)) {
        return Err("Tento adresár slúži iba správcom servera, ZORA ho nepripája.".to_owned());
    }
    if share.chars().count() > MAX_SHARE {
        return Err(format!(
            "Názov adresára môže mať najviac {MAX_SHARE} znakov."
        ));
    }
    check_dots(share)
}

fn check_folder(folder: &str) -> Result<(), String> {
    let forbidden = |c: &char| is_hidden(*c) || FORBIDDEN_FOLDER.contains(*c);
    if let Some(c) = folder.chars().find(forbidden) {
        return Err(wrong_character(c, "názve priečinka"));
    }
    check_dots(folder)
}

/// Bodky a medzery na konci Windows odsekne, takže by cesta viedla inam, než je napísané. Patrí sem
/// aj „..“.
fn check_dots(name: &str) -> Result<(), String> {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.starts_with(' ') {
        return Err("Časť cesty je prázdna alebo má na kraji bodku či medzeru.".to_owned());
    }
    Ok(())
}

/// Meno konta na serveri: samotné, alebo so serverom či doménou.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct User(String);

impl PartialEq for User {
    fn eq(&self, other: &Self) -> bool {
        same(&self.0, &other.0)
    }
}

impl Eq for User {}

impl TryFrom<String> for User {
    type Error = String;

    /// Chyba je veta pre človeka a meno v nej nie je.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let (domain, name) = text.split_once('\\').unwrap_or(("-", &text));
        let forbidden = |c: &char| is_hidden(*c) || FORBIDDEN.contains(*c);
        if let Some(c) = domain.chars().chain(name.chars()).find(forbidden) {
            return Err(wrong_character(c, "mene"));
        }
        if domain.is_empty() || name.is_empty() || text.trim() != text {
            return Err("Meno nie je úplné.".to_owned());
        }
        if text.encode_utf16().count() > MAX {
            return Err(format!("Meno môže mať najviac {MAX} znakov."));
        }
        Ok(Self(text))
    }
}

impl From<User> for String {
    fn from(user: User) -> Self {
        user.0
    }
}

impl fmt::Display for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Čo je dnes pod písmenom disku.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// Kam disk vedie.
    pub path: SharePath,
    /// Či ho Windows pripojí aj po ďalšom prihlásení.
    pub remembered: bool,
}

/// Údaje k serveru zapamätané v Správcovi poverení. Heslo sa prečítať nedá.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    /// Meno.
    pub user: User,
    /// Či ich uložila ZORA a nikto ich odvtedy nezmenil.
    pub by_zora: bool,
}

/// Overené údaje od človeka, bez hesla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// Pod akým písmenom.
    pub letter: Letter,
    /// Ktorý adresár.
    pub path: SharePath,
    /// Meno; `None` znamená pripojiť sa údajmi, ktoré Windows už má.
    pub user: Option<User>,
    /// Čo s heslom.
    pub password: Password,
}

/// Čo človek urobil s heslom.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Password {
    /// Nič, pole je prázdne.
    #[default]
    Missing,
    /// Výslovne označil, že konto heslo nemá.
    Empty,
    /// Napísal ho.
    Typed,
}

/// Čo človek vyplnil, zatiaľ neoverené. Heslo tu nie je, iba či ho napísal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// Písmeno disku.
    pub letter: String,
    /// Cesta.
    pub path: String,
    /// Meno.
    pub user: String,
    /// Heslo.
    pub password: Password,
}

/// Pole, ktoré treba opraviť.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Field {
    /// Písmeno disku.
    Letter,
    /// Cesta.
    Path,
    /// Meno.
    User,
    /// Heslo.
    Password,
}

/// Čo je zle a kde. Text je veta pre človeka.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Pole.
    pub field: Field,
    /// Dôvod.
    pub text: String,
}

impl Problem {
    fn new(field: Field, text: impl Into<String>) -> Self {
        let text = text.into();
        Self { field, text }
    }
}

impl Form {
    /// Či človek ešte nič nevyplnil. Písmeno je predvyplnené, to sa nepočíta.
    pub fn is_empty(&self) -> bool {
        self.path.trim().is_empty()
            && self.user.trim().is_empty()
            && self.password == Password::Missing
    }

    /// Overí, čo človek vyplnil, samo o sebe aj podľa toho, čo na počítači už je.
    pub fn check(&self, system: &dyn System) -> Result<Drive, Problem> {
        let drive = self.parse()?;
        drive.check(system)?;
        Ok(drive)
    }

    /// Overí, čo človek vyplnil, iba samo o sebe. Medzery na kraji a lomka na konci cesty sa
    /// odseknú, zvyknú ostať po kopírovaní.
    pub fn parse(&self) -> Result<Drive, Problem> {
        let path = self.path.trim();
        let path = path.strip_suffix('\\').unwrap_or(path).to_owned();
        let path = SharePath::try_from(path).map_err(|why| Problem::new(Field::Path, why))?;
        let letter = Letter::try_from(self.letter.parse::<char>().unwrap_or_default());
        let letter = letter.map_err(|why| Problem::new(Field::Letter, why))?;
        let user = match self.user.trim() {
            "" if self.password == Password::Missing => None,
            "" => return Err(Problem::new(Field::User, "K heslu patrí aj meno.")),
            name => {
                let user = User::try_from(name.to_owned());
                Some(user.map_err(|why| Problem::new(Field::User, why))?)
            }
        };
        Ok(Drive {
            letter,
            path,
            user,
            password: self.password,
        })
    }
}

/// Vyplní disk do vybraných volieb. Vráti ho, keď sa medzi nimi pripája; heslo potom dostane iba
/// to, čo ho odovzdá Windows. Údaje, ktoré k výberu nepatria alebo s heslom nesedia, sú chyba.
pub fn fill(
    system: &dyn System,
    settings: &mut [Setting],
    form: Option<&Form>,
    secret: &Secret,
) -> Result<Option<Drive>, String> {
    let mut chosen = settings.iter_mut();
    let setting = chosen.find(|setting| setting.drive_example().is_some());
    let (setting, form) = match (setting, form) {
        (None, None) if secret.is_empty() => return Ok(None),
        (Some(setting), Some(form)) if secret.is_empty() != (form.password == Password::Typed) => {
            (setting, form)
        }
        _ => return Err("Údaje o sieťovom adresári nie sú úplné, vyplň ich znova.".to_owned()),
    };
    let drive = form.check(system);
    let drive = drive.map_err(|problem| format!("{}: {}", setting.name, problem.text))?;
    *setting = setting.with_drive(&drive);
    Ok(Some(drive))
}

/// Čo je dnes pod písmenom; `Err` je dôvod, prečo sa použiť nedá.
fn connected(system: &dyn System, letter: Letter) -> Result<Option<Connection>, String> {
    match system.read(&Place::NetworkDrive(letter)) {
        Ok(Reading::Found(State::NetworkDrive(now))) => Ok(now),
        Ok(Reading::Absent(reason)) => Err(reason),
        Ok(Reading::Found(_)) => Err("Windows hlási nečakaný údaj".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

/// Voľné písmená v poradí, v akom ich treba ponúknuť.
pub fn free_letters(system: &dyn System) -> Vec<Letter> {
    let free = |letter: &Letter| connected(system, *letter) == Ok(None);
    Letter::all().filter(free).collect()
}

impl Drive {
    /// Čo už existuje, to ZORA neprepíše. Preto treba vedieť vopred, či tomu nič neprekáža.
    fn check(&self, system: &dyn System) -> Result<(), Problem> {
        let letter = self.letter;
        let no_letter = |why| Err(Problem::new(Field::Letter, why));
        let already = match connected(system, letter) {
            Ok(None) => false,
            Ok(Some(now)) if now.path == self.path && now.remembered => true,
            Ok(Some(now)) if now.path == self.path => {
                return no_letter(format!(
                    "Adresár už je pripojený ako disk {letter}, ale iba do odhlásenia. Odpoj ho \
                     v Prieskumníkovi a skús to znova."
                ));
            }
            Ok(Some(_)) => {
                return no_letter(format!(
                    "Pod písmenom {letter} už je iný sieťový adresár, vyber iné."
                ));
            }
            Err(why) => {
                return no_letter(format!(
                    "Písmeno {letter} sa použiť nedá, vyber iné: {why}."
                ));
            }
        };
        let here = |other: &Letter| {
            *other != letter
                && connected(system, *other)
                    .is_ok_and(|now| now.is_some_and(|now| now.path == self.path))
        };
        if let (false, Some(other)) = (already, Letter::all().find(here)) {
            return no_letter(format!(
                "Tento adresár už je pripojený ako disk {other}, ďalšie písmeno netreba."
            ));
        }
        let Some(user) = &self.user else {
            return Ok(());
        };
        match system.read(&Place::NetworkLogin(self.path.server())) {
            Ok(Reading::Found(State::NetworkLogin(None))) => {
                if self.password == Password::Missing {
                    return Err(Problem::new(
                        Field::Password,
                        "Napíš heslo, alebo označ, že konto heslo nemá.",
                    ));
                }
            }
            Ok(Reading::Found(State::NetworkLogin(Some(login))))
                if already && login.user == *user => {}
            Err(error) => {
                let why = format!("Zapamätané údaje sa nedajú zistiť: {error}.");
                return Err(Problem::new(Field::User, why));
            }
            Ok(_) => {
                return Err(Problem::new(
                    Field::User,
                    "Windows už má k tomuto serveru zapamätané údaje a ZORA ich nemení. Nechaj \
                     meno aj heslo prázdne a použijú sa. Ak neplatia, najprv ich odstráň \
                     v Správcovi poverení.",
                ));
            }
        }
        Ok(())
    }

    /// Na čo treba človeka upozorniť skôr, než to potvrdí.
    pub fn note(&self) -> Option<&'static str> {
        match (&self.user, self.password) {
            (None, _) => Some(
                "Použijú sa údaje, ktoré Windows už má: zapamätané k tomuto serveru, inak meno \
                 a heslo prihláseného konta.",
            ),
            (Some(_), Password::Empty) => {
                Some("Bez hesla: k adresáru sa potom dostane každý v sieti, kto pozná meno konta.")
            }
            (Some(_), _) => None,
        }
    }
}

impl Setting {
    /// Príklad cesty, ak voľba pripája sieťový adresár; `None` pri každej inej.
    pub fn drive_example(&self) -> Option<&str> {
        let mut operations = self.operations.iter();
        operations.find_map(|operation| match operation {
            Operation::NetworkDrive(drive) => Some(drive.example.as_str()),
            _ => None,
        })
    }

    /// Údaje, ktorými je voľba vyplnená.
    pub fn drive(&self) -> Option<&Drive> {
        let mut operations = self.operations.iter();
        operations.find_map(|operation| match operation {
            Operation::NetworkDrive(drive) => drive.drive.as_ref(),
            _ => None,
        })
    }

    /// Voľba, ktorá pripojí tento disk. Bez mena si niet čo zapamätať.
    pub fn with_drive(&self, drive: &Drive) -> Self {
        let mut setting = self.clone();
        setting.operations.retain_mut(|operation| match operation {
            Operation::NetworkLogin(login) => {
                login.drive = Some(drive.clone());
                drive.user.is_some()
            }
            Operation::NetworkDrive(own) => {
                own.drive = Some(drive.clone());
                true
            }
            _ => true,
        });
        setting
    }

    /// Či voľba čaká, kým do nej človek niečo napíše. Dovtedy nemení nič.
    pub fn is_blank(&self) -> bool {
        self.field().is_some_and(|field| field.text.is_none())
            || self.drive_example().is_some() && self.drive().is_none()
    }
}
