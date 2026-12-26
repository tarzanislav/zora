//! Overenie katalógu. Chráni pred preklepom aj pred nastavením, ktoré by počítaču ublížilo.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::background::is_package;
use crate::drive::SharePath;
use crate::names::Named;
use crate::state::Place;

use super::model::{
    CatalogFile, Hive, Operation, PowerOperation, RegistryData, RegistryOperation, Scope,
    ServiceOperation, ServiceStart, Setting,
};

/// Chyba v katalógu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Súbor katalógu.
    pub file: String,
    /// Označenie nastavenia, ak je známe.
    pub setting: Option<String>,
    /// Riadok v súbore, ak je známy.
    pub line: Option<usize>,
    /// Čo je zle.
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        if let Some(setting) = &self.setting {
            write!(f, " [{setting}]")?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for Problem {}

/// Weby, na ktoré smie odkazovať zdroj nastavenia.
const SOURCE_HOSTS: &[&str] = &[
    "learn.microsoft.com",
    "support.microsoft.com",
    "chromeenterprise.google",
    "support.google.com",
    "mozilla.github.io",
];

/// Prvá zostava Windows 11.
pub(crate) const FIRST_WINDOWS_11_BUILD: u32 = 22000;
/// Horná hranica odhalí preklep; skutočné zostavy majú päť číslic.
const LAST_PLAUSIBLE_BUILD: u32 = 99999;

const MAX_NAME: usize = 80;
const MAX_TEXT: usize = 800;

/// Kľúče, pod ktoré smie zapisovať nastavenie počítača.
const COMPUTER_KEYS: &[&str] = &[
    r"SOFTWARE\Policies\Microsoft",
    r"SOFTWARE\Policies\Google\Chrome",
    r"SOFTWARE\Policies\Mozilla\Firefox",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion",
    r"SYSTEM\CurrentControlSet\Control",
];
/// Kľúče, pod ktoré smie zapisovať nastavenie konta. Politiky konta tu nie sú: Windows ich nedovolí
/// zapísať bez práv správcu a skrytá časť do konta nezapisuje.
const ACCOUNT_KEYS: &[&str] = &[
    r"Software\Microsoft\Windows\CurrentVersion",
    r"Control Panel",
    r"AppEvents",
];
/// Kľúče vyhradené pre politiky (počítač aj konto).
const POLICY_KEYS: &[&str] = &[
    r"SOFTWARE\Policies\Microsoft",
    r"SOFTWARE\Policies\Google\Chrome",
    r"SOFTWARE\Policies\Mozilla\Firefox",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies",
];
/// Výnimky z povolených kľúčov: automatické spúšťanie programov a overovanie prihlásenia.
/// Zápisom sem by sa z nastavovača stal nástroj na spustenie cudzieho programu.
const FORBIDDEN_KEYS: &[&str] = &[
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run",
    r"SYSTEM\CurrentControlSet\Control\Lsa",
    r"SYSTEM\CurrentControlSet\Control\SafeBoot",
];
/// Politiky konta mimo `Software\Policies`; ani tie bežné konto nezapíše.
const ACCOUNT_POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies";

/// Overí prečítané súbory ako jeden celok a vráti všetky chyby naraz.
pub fn validate(files: &[(&str, CatalogFile)]) -> Vec<Problem> {
    let mut problems = check_groups(files);
    problems.extend(check_conflicts(files));
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for (file, catalog) in files {
        if catalog.settings.is_empty() {
            problems.push(Problem {
                file: (*file).to_owned(),
                setting: None,
                line: None,
                message: "súbor neobsahuje žiadne nastavenie".to_owned(),
            });
        }
        for setting in &catalog.settings {
            let mut messages = Vec::new();
            if let Some(first) = seen.insert(&setting.id, file) {
                messages.push(format!("označenie sa opakuje, prvýkrát je v {first}"));
            }
            check_setting(setting, &mut messages);
            problems.extend(messages.into_iter().map(|message| Problem {
                file: (*file).to_owned(),
                setting: Some(setting.id.clone()),
                line: None,
                message,
            }));
        }
    }
    problems
}

/// Skupiny sú spoločné pre všetky súbory: každá je raz, nie je prázdna a nastavenie sa hlási iba do
/// takej, ktorá existuje.
fn check_groups(files: &[(&str, CatalogFile)]) -> Vec<Problem> {
    let problem = |file: &str, setting: Option<&Setting>, message: String| Problem {
        file: file.to_owned(),
        setting: setting.map(|setting| setting.id.clone()),
        line: None,
        message,
    };
    let settings = || files.iter().flat_map(|(_, catalog)| &catalog.settings);
    let mut problems = Vec::new();
    let mut known = HashSet::new();
    for (file, catalog) in files {
        for group in &catalog.groups {
            let id = &group.id;
            let mut messages = Vec::new();
            check_text("názov skupiny", &group.name, MAX_NAME, &mut messages);
            if !is_valid_id_part(id) {
                messages.push(format!("označenie skupiny „{id}“ nemá správny tvar"));
            }
            if !known.insert(id.as_str()) {
                messages.push(format!("skupina „{id}“ je uvedená dvakrát"));
            }
            if settings().all(|setting| setting.group != *id) {
                messages.push(format!("skupina „{id}“ je prázdna"));
            }
            problems.extend(messages.into_iter().map(|text| problem(file, None, text)));
        }
    }
    for (file, catalog) in files {
        for setting in &catalog.settings {
            if !known.contains(setting.group.as_str()) {
                let message = format!("skupina „{}“ neexistuje", setting.group);
                problems.push(problem(file, Some(setting), message));
            }
        }
    }
    problems
}

/// Dve voľby, ktoré menia to isté miesto na iný stav, sa musia vylučovať. Inak by sa dali vybrať obe
/// a druhá by prvú potichu prepísala.
fn check_conflicts(files: &[(&str, CatalogFile)]) -> Vec<Problem> {
    let settings = files
        .iter()
        .flat_map(|(file, catalog)| catalog.settings.iter().map(move |setting| (file, setting)));
    let mut problems = Vec::new();
    let mut earlier: Vec<(&Setting, Vec<Option<Place>>)> = Vec::new();
    for (file, setting) in settings {
        let mut messages = Vec::new();
        let places: Vec<_> = setting.operations.iter().map(Operation::place).collect();
        for (other, taken) in &earlier {
            let (id, conflict) = (&other.id, setting.conflicts_with(other));
            let differs = |(place, operation): (&Option<Place>, &Operation)| {
                let taken = taken.iter().zip(&other.operations);
                let mut same = taken.filter(|(taken, _)| match (place, taken) {
                    (Some(place), Some(taken)) => place.is_same(taken),
                    _ => false,
                });
                same.any(|(_, other)| other != operation)
            };
            if conflict && setting.recommended && other.recommended {
                messages.push(format!("vylučuje sa s „{id}“ a obe sú vopred zaškrtnuté"));
            }
            if !conflict && places.iter().zip(&setting.operations).any(differs) {
                messages.push(format!(
                    "mení to isté miesto ako „{id}“, preto ju má vylučovať"
                ));
            }
        }
        for id in &setting.excludes {
            let mut all = files.iter().flat_map(|(_, catalog)| &catalog.settings);
            if *id == setting.id || all.all(|other| other.id != *id) {
                messages.push(format!("vylučuje voľbu „{id}“, ktorá v katalógu nie je"));
            }
        }
        problems.extend(messages.into_iter().map(|message| Problem {
            file: (*file).to_owned(),
            setting: Some(setting.id.clone()),
            line: None,
            message,
        }));
        earlier.push((setting, places));
    }
    problems
}

fn check_setting(setting: &Setting, out: &mut Vec<String>) {
    if !is_valid_id(&setting.id) {
        out.push(
            "označenie má mať tvar skupina.nazov z malých písmen bez diakritiky, číslic a spojovníkov"
                .to_owned(),
        );
    }
    check_text("názov", &setting.name, MAX_NAME, out);
    check_text("popis", &setting.description, MAX_TEXT, out);
    check_text("vedľajší účinok", &setting.side_effect, MAX_TEXT, out);
    if setting.sources.is_empty() {
        out.push("chýba zdroj".to_owned());
    }
    for (index, source) in setting.sources.iter().enumerate() {
        if !is_valid_source(source) {
            out.push(format!(
                "zdroj musí byť https stránka na {}",
                SOURCE_HOSTS.join(" alebo ")
            ));
        }
        if setting.sources[..index].contains(source) {
            out.push("ten istý zdroj je uvedený dvakrát".to_owned());
        }
    }
    if setting.editions.is_empty() {
        out.push("chýba edícia Windows".to_owned());
    }
    for (index, edition) in setting.editions.iter().enumerate() {
        if setting.editions[..index].contains(edition) {
            out.push(format!("edícia {edition:?} je uvedená dvakrát"));
        }
    }
    if !(FIRST_WINDOWS_11_BUILD..=LAST_PLAUSIBLE_BUILD).contains(&setting.min_build) {
        out.push(format!("zostava {} nie je Windows 11", setting.min_build));
    }
    if setting.operations.is_empty() {
        out.push("chýba operácia".to_owned());
    }
    // Iba odkazy a domovská stránka idú do viacerých prehliadačov.
    let what = setting.field().map(|field| field.name);
    let several = setting.operations.len() > 1 && !what.is_some_and(Named::is_in_browsers);
    if setting.field().is_some() && (setting.recommended || several) {
        out.push("voľba s textom má mať jedinú operáciu a nesmie byť vopred zaškrtnutá".to_owned());
    }
    let copies = setting.operations.iter().filter_map(|own| match own {
        Operation::Browser(own) => Some(own.name),
        _ => None,
    });
    if copies
        .into_iter()
        .any(|copy| !copy.is_in_browsers() || Some(copy) != what)
    {
        out.push("text pre ďalší prehliadač nemá vo voľbe svoje pole".to_owned());
    }
    for (index, operation) in setting.operations.iter().enumerate() {
        // Dve operácie s tým istým miestom by sa navzájom prepisovali a druhý beh by stále niečo
        // menil.
        if setting.operations[..index]
            .iter()
            .any(|earlier| same_target(earlier, operation))
        {
            out.push("dve operácie menia to isté miesto".to_owned());
        }
        check_operation(setting.scope, operation, out);
    }
}

fn check_operation(scope: Scope, operation: &Operation, out: &mut Vec<String>) {
    // Časť pre počítač a časť pre konto bežia s inými právami, preto má väčšina operácií pevne
    // určené, kam patrí. Pri registri to rozhoduje jeho koreň.
    match (operation, scope) {
        (Operation::Registry(_) | Operation::Policy(_), _)
        | (
            Operation::SystemParameter(_)
            | Operation::Explorer(_)
            | Operation::SoundScheme(_)
            | Operation::StickyKeysShortcut(_)
            | Operation::NetworkLogin(_)
            | Operation::NetworkDrive(_)
            | Operation::BackgroundApp(_),
            Scope::Account,
        )
        | (Operation::Startup(_), _)
        | (
            Operation::Service(_)
            | Operation::Power(_)
            | Operation::TimeZone(_)
            | Operation::Text(_)
            | Operation::Browser(_)
            | Operation::Special(_),
            Scope::Computer,
        ) => {}
        (_, Scope::Account) => {
            out.push("túto operáciu možno použiť iba pre počítač, nie pre konto".to_owned());
        }
        (_, Scope::Computer) => {
            out.push("túto operáciu možno použiť iba pre konto, nie pre počítač".to_owned());
        }
    }
    match operation {
        Operation::Registry(registry) => check_registry(scope, registry, out),
        Operation::Policy(registry) => {
            check_registry(scope, registry, out);
            if !POLICY_KEYS.iter().any(|p| is_under(&registry.key, p)) {
                out.push("politika musí byť v časti registra vyhradenej pre politiky".to_owned());
            }
        }
        Operation::Service(service) => check_service(service, out),
        Operation::Power(power) => check_power(power, out),
        Operation::TimeZone(zone) => {
            if !is_time_zone_id(&zone.id) {
                out.push("označenie časového pásma má nesprávny tvar".to_owned());
            }
        }
        Operation::Text(field) => {
            check_text("názov poľa", &field.label, MAX_NAME, out);
            check_text("nápoveda k poľu", &field.hint, MAX_TEXT, out);
            if let Err(problem) = field.name.check(&field.example) {
                out.push(format!("príklad neprejde vlastným pravidlom: {problem}"));
            }
        }
        Operation::NetworkDrive(drive) => {
            if let Err(problem) = SharePath::try_from(drive.example.clone()) {
                out.push(format!("príklad neprejde vlastným pravidlom: {problem}"));
            }
        }
        Operation::BackgroundApp(app) => {
            check_text("názov aplikácie pre človeka", &app.label, MAX_NAME, out);
            if !is_package(&app.package) {
                out.push("rodinné meno balíka má nesprávny tvar".to_owned());
            }
        }
        // Všetko, čo sa v nich dá uviesť, je pevný zoznam; program po štarte v katalógu nebýva.
        Operation::SystemParameter(_)
        | Operation::Explorer(_)
        | Operation::SoundScheme(_)
        | Operation::StickyKeysShortcut(_)
        | Operation::NetworkLogin(_)
        | Operation::Browser(_)
        | Operation::Startup(_)
        | Operation::Special(_) => {}
    }
}

fn same_target(a: &Operation, b: &Operation) -> bool {
    match (a.place(), b.place()) {
        (Some(a), Some(b)) => a.is_same(&b),
        _ => a == b,
    }
}

fn check_registry(scope: Scope, registry: &RegistryOperation, out: &mut Vec<String>) {
    let (hive, allowed) = match scope {
        Scope::Computer => (Hive::LocalMachine, COMPUTER_KEYS),
        Scope::Account => (Hive::CurrentUser, ACCOUNT_KEYS),
    };
    if registry.hive != hive {
        out.push(match scope {
            Scope::Computer => "nastavenie počítača smie zapisovať iba do HKLM".to_owned(),
            Scope::Account => "nastavenie konta smie zapisovať iba do HKCU".to_owned(),
        });
    }
    if !is_valid_key(&registry.key) {
        out.push("kľúč registra má nesprávny tvar".to_owned());
    }
    if !allowed.iter().any(|p| is_under(&registry.key, p)) {
        out.push("kľúč registra nie je medzi povolenými".to_owned());
    }
    if scope == Scope::Account && is_under(&registry.key, ACCOUNT_POLICIES) {
        out.push("politiku konta bežné konto zapísať nesmie".to_owned());
    }
    if FORBIDDEN_KEYS.iter().any(|p| is_under(&registry.key, p)) {
        out.push("tento kľúč registra je zakázaný z bezpečnostných dôvodov".to_owned());
    }
    if registry.value.is_empty() || registry.value.trim() != registry.value {
        out.push("názov hodnoty registra je prázdny alebo má na kraji medzeru".to_owned());
    }
    let text = match &registry.data {
        RegistryData::String(text) | RegistryData::ExpandString(text) => text.as_str(),
        RegistryData::Dword(_) | RegistryData::Qword(_) => "",
    };
    // Pôvodná hodnota sa ukladá do záznamu a tam heslo nesmie byť.
    let is_text = matches!(
        registry.data,
        RegistryData::String(_) | RegistryData::ExpandString(_)
    );
    if is_text && registry.value.to_ascii_lowercase().contains("password") {
        out.push("heslo do katalógu ani do záznamu nepatrí".to_owned());
    }
    if has_control(&registry.value) || has_control(text) {
        out.push("hodnota registra obsahuje riadiaci znak".to_owned());
    }
    if touches_webview2(&registry.key) || touches_webview2(&registry.value) {
        out.push(WEBVIEW2_MESSAGE.to_owned());
    }
    check_words(registry, out);
}

/// Bez slov by okno ukázalo iba technický názov a číslo.
fn check_words(registry: &RegistryOperation, out: &mut Vec<String>) {
    check_text("názov pre človeka", &registry.label, MAX_NAME, out);
    check_text("význam chýbajúcej hodnoty", &registry.unset, MAX_NAME, out);
    let mut texts = HashSet::from([&registry.unset]);
    for (index, word) in registry.states.iter().enumerate() {
        check_text("význam údaja", &word.text, MAX_NAME, out);
        if !word.data.same_type(&registry.data) {
            out.push("význam má údaj iného typu, než sa zapisuje".to_owned());
        }
        let earlier = &registry.states[..index];
        if !texts.insert(&word.text) || earlier.iter().any(|other| other.data == word.data) {
            out.push("dva údaje majú rovnaký význam alebo jeden údaj dva".to_owned());
        }
    }
    if registry
        .states
        .iter()
        .all(|word| word.data != registry.data)
    {
        out.push("chýba význam údaja, ktorý sa zapisuje".to_owned());
    }
}

const WEBVIEW2_MESSAGE: &str = "nastavenie zasahuje do Edge WebView2 alebo jeho aktualizácií; potrebuje ho okno ZORY aj Windows";

/// Chráni sa aj celý EdgeUpdate: jeho politiky vedia zablokovať inštaláciu či aktualizáciu WebView2.
fn touches_webview2(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("webview") || text.contains("edgeupdate")
}

fn check_service(service: &ServiceOperation, out: &mut Vec<String>) {
    check_text("názov služby pre človeka", &service.label, MAX_NAME, out);
    let ok = !service.name.is_empty()
        && service
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !ok {
        out.push("názov služby má nesprávny tvar".to_owned());
    }
    if service.stop && service.start != ServiceStart::Disabled {
        out.push("zastaviť sa dá iba služba, ktorá sa zároveň zakáže".to_owned());
    }
    if touches_webview2(&service.name) {
        out.push(WEBVIEW2_MESSAGE.to_owned());
    }
}

fn check_power(power: &PowerOperation, out: &mut Vec<String>) {
    if !is_guid(&power.subgroup) || !is_guid(&power.setting) {
        out.push("skupina aj nastavenie napájania musia byť GUID malými písmenami".to_owned());
    }
    if power.ac.is_none() && power.dc.is_none() {
        out.push("napájanie nemá určenú žiadnu hodnotu".to_owned());
    }
}

/// Či text môže byť označením časového pásma. Existenciu pásma zistí až Windows.
pub(crate) fn is_time_zone_id(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '+' | '(' | ')' | '_')
        })
}

pub(crate) fn check_text(what: &str, text: &str, max: usize, out: &mut Vec<String>) {
    if text.is_empty() || text.trim() != text {
        out.push(format!("{what} je prázdny alebo má na kraji medzeru"));
    }
    if text.chars().count() > max {
        out.push(format!("{what} je dlhší ako {max} znakov"));
    }
    if has_control(text) {
        out.push(format!("{what} obsahuje riadiaci znak"));
    }
}

pub(crate) fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

pub(crate) fn is_valid_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    parts.len() == 2 && parts.into_iter().all(is_valid_id_part)
}

fn is_valid_id_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('-')
        && !part.ends_with('-')
        && part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Porovnáva sa celý názov servera, takže neprejde ani `learn.microsoft.com.example.org`,
/// ani `learn.microsoft.com@example.org`, ani iný port.
fn is_valid_source(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    SOURCE_HOSTS.contains(&host)
        && !path.is_empty()
        && path
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'<' | b'>'))
}

fn is_valid_key(key: &str) -> bool {
    key.split('\\')
        .all(|part| !part.is_empty() && part.trim() == part && !part.contains('/'))
        && !has_control(key)
}

/// Či je kľúč `prefix` alebo niečo pod ním. Register nerozlišuje veľké a malé písmená.
fn is_under(key: &str, prefix: &str) -> bool {
    let mut parts = key.split('\\');
    prefix
        .split('\\')
        .all(|p| parts.next().is_some_and(|k| k.eq_ignore_ascii_case(p)))
}

pub(crate) fn is_guid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}
