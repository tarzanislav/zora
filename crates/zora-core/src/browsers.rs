//! Odkazy a domovská stránka v prehliadačoch.
//!
//! Zoznam aj adresa prichádzajú z okna, z profilu alebo od druhej časti programu, preto sa im neverí.
//! Overujú sa iba tu, okno aj skrytá časť sa pýtajú rovnako. Kam sa zapíšu, určuje jedine [`Browser`]
//! a JSON pre prehliadač skladá ZORA sama.

use std::net::Ipv6Addr;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::catalog::{BrowserOperation, Hive, Operation, RegistryData, Setting, TextOperation};
use crate::describe::{count, name};
use crate::names::{Named, is_invisible};
use crate::state::{Place, State};
use crate::system::{Reading, System, SystemError};

/// Najviac odkazov v zozname.
const MAX_LINKS: usize = 60;
/// Najdlhší názov odkazu a priečinka v znakoch.
const MAX_NAME: usize = 80;
/// Najdlhšia adresa v bajtoch.
const MAX_ADDRESS: usize = 2000;
/// Najdlhší zoznam v podobe pre prehliadač, v bajtoch. Zmestí sa aj do profilu a žiadosti.
const MAX_LIST: usize = 16 * 1024;
/// Koľko názvov odkazov sa vymenuje v okne.
const MAX_SHOWN: usize = 5;

/// Prehliadač, ktorý vie ZORA nastaviť.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Browser {
    /// Google Chrome.
    Chrome,
    /// Microsoft Edge.
    Edge,
    /// Mozilla Firefox.
    Firefox,
}

impl Browser {
    /// Všetky prehliadače.
    pub const ALL: [Self; 3] = [Self::Chrome, Self::Edge, Self::Firefox];

    /// Názov pre človeka.
    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Firefox => "Firefox",
        }
    }

    /// Názov s predložkou.
    pub(crate) fn within(self) -> &'static str {
        match self {
            Self::Chrome => "v Chrome",
            Self::Edge => "v Edge",
            Self::Firefox => "vo Firefoxe",
        }
    }

    /// Kľúč s politikami prehliadača v `HKLM`.
    fn policies(self) -> &'static str {
        match self {
            Self::Chrome => r"SOFTWARE\Policies\Google\Chrome",
            Self::Edge => r"SOFTWARE\Policies\Microsoft\Edge",
            Self::Firefox => r"SOFTWARE\Policies\Mozilla\Firefox",
        }
    }

    /// Ktorého prehliadača sa miesto týka.
    fn of(place: &Place) -> Option<Self> {
        match place {
            Place::InitialPreferences(browser) => Some(*browser),
            Place::Registry { key, .. } => Self::ALL.into_iter().find(|browser| {
                let own = browser.policies();
                key.get(..own.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(own))
            }),
            _ => None,
        }
    }
}

/// Kam sa v prehliadači zapíšu odkazy alebo domovská stránka. Chrome a Edge politiku o domovskej
/// stránke mimo organizácie ignorujú, preto majú súbor s počiatočnými nastaveniami.
pub(crate) fn place(what: Named, browser: Browser) -> Place {
    let (path, value) = match (what, browser) {
        (Named::Homepage, Browser::Firefox) => (r"\Homepage", "URL"),
        (Named::Homepage, _) => return Place::InitialPreferences(browser),
        (_, Browser::Edge) => ("", "ManagedFavorites"),
        _ => ("", "ManagedBookmarks"),
    };
    Place::Registry {
        hive: Hive::LocalMachine,
        key: format!("{}{path}", browser.policies()),
        value: value.to_owned(),
    }
}

/// Čo na tomto mieste prehliadač má, ak sú to odkazy alebo domovská stránka.
pub(crate) fn at(place: &Place) -> Option<(Named, Browser)> {
    let browser = Browser::of(place)?;
    let mut all = [Named::Links, Named::Homepage].into_iter();
    let what = all.find(|what| self::place(*what, browser).is_same(place))?;
    Some((what, browser))
}

/// Zoznam odkazov tak, ako ho zadal človek. V rovnakej podobe je aj v profile, preto majú polia
/// slovenské názvy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Links {
    /// Názov priečinka na lište záložiek.
    #[serde(rename = "priecinok")]
    pub folder: String,
    /// Odkazy v poradí, v akom sa ukážu.
    #[serde(rename = "zoznam")]
    pub list: Vec<Link>,
    /// Nahradiť aj odkazy, ktoré v počítači určil niekto iný.
    #[serde(
        rename = "nahradit",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub replace: bool,
}

/// Jeden odkaz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// Názov, ktorý sa ukáže.
    #[serde(rename = "nazov")]
    pub name: String,
    /// Adresa stránky.
    #[serde(rename = "adresa")]
    pub address: String,
}

/// Čo je v zozname zle. Text zoznam necituje, smie teda aj do denníka.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    /// Veta pre človeka.
    pub text: String,
    /// Poradie zlého odkazu od nuly; `None`, keď je zlý názov priečinka alebo celý zoznam.
    pub link: Option<usize>,
}

impl Links {
    /// Prečíta a celý overí zoznam.
    pub fn parse(text: &str) -> Result<Self, Wrong> {
        let whole = |text: &str| Wrong {
            text: text.to_owned(),
            link: None,
        };
        // Chyba od `serde_json` by obsah citovala.
        let links: Self =
            serde_json::from_str(text).map_err(|_| whole("Zoznam odkazov sa nedá prečítať."))?;
        if links.list.is_empty() {
            return Err(whole("Pridaj aspoň jeden odkaz."));
        }
        if links.list.len() > MAX_LINKS {
            let (own, max) = (links.list.len(), MAX_LINKS);
            return Err(whole(&format!(
                "Odkazov môže byť najviac {max}, tu ich je {own}."
            )));
        }
        check_name(&links.folder).map_err(|problem| whole(&format!("Priečinok: {problem}.")))?;
        for (index, link) in links.list.iter().enumerate() {
            let checked = check_name(&link.name).and_then(|()| check_address(&link.address));
            checked.map_err(|problem| Wrong {
                text: format!("Odkaz č. {}: {problem}.", index + 1),
                link: Some(index),
            })?;
        }
        if links.policy().len() > MAX_LIST {
            return Err(whole("Zoznam je pridlhý, uber odkazy alebo skráť adresy."));
        }
        Ok(links)
    }

    /// Podoba, v akej zoznam ide medzi oknom a skrytou časťou; prečíta ju [`Self::parse`].
    pub fn to_text(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Podoba, ktorej rozumejú všetky tri prehliadače.
    fn policy(&self) -> String {
        let folder = json!({ "toplevel_name": self.folder });
        let links = self.list.iter();
        let links = links.map(|link| json!({ "name": link.name, "url": link.address }));
        Value::Array([folder].into_iter().chain(links).collect()).to_string()
    }
}

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        Err("chýba názov")
    } else if name.trim() != name {
        Err("názov má na kraji medzeru")
    } else if name.chars().any(is_invisible) {
        Err("v názve je znak, ktorý tam byť nemôže")
    } else if name.chars().count() > MAX_NAME {
        Err("názov je pridlhý, stačí 80 znakov")
    } else {
        Ok(())
    }
}

/// Overí adresu stránky. Iná než `http` a `https` neprejde, takže odkaz nevie spustiť program ani kód.
pub(crate) fn check_address(address: &str) -> Result<(), &'static str> {
    if address.is_empty() {
        return Err("chýba adresa");
    }
    let scheme = ["https://", "http://"].into_iter().find(|scheme| {
        let start = address.get(..scheme.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    let Some(rest) = scheme.and_then(|scheme| address.get(scheme.len()..)) else {
        return Err("adresa sa musí začínať https:// alebo http://");
    };
    if address.len() > MAX_ADDRESS {
        return Err("adresa je pridlhá");
    }
    if address.contains(char::is_whitespace) {
        return Err("v adrese je medzera");
    }
    // Firefox berie zvislú čiaru ako oddeľovač domovských stránok, popri jednej by tak otvoril ďalšiu.
    if address.contains('|') {
        return Err("v adrese nesmie byť zvislá čiara");
    }
    // Opačnú lomku berú prehliadače ako obyčajnú, server by tak mohol byť iný, než sa zdá.
    if address.chars().any(|c| is_invisible(c) || c == '\\') {
        return Err("v adrese je znak, ktorý tam byť nemôže");
    }
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if server.contains('@') {
        return Err("v adrese nesmie byť meno ani heslo");
    }
    if is_server(server) {
        Ok(())
    } else {
        Err("v adrese je zle napísaný server")
    }
}

/// Názov servera alebo jeho adresa, prípadne s portom. Diakritika v názve neprekáža.
fn is_server(server: &str) -> bool {
    let (host, port) = match server.rfind(':') {
        Some(colon) if !server.ends_with(']') => {
            let (host, port) = server.split_at(colon);
            (host, port.get(1..))
        }
        _ => (server, None),
    };
    let address = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let is_part = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || "-_".contains(c))
    };
    let digits = |port: &str| port.bytes().all(|b| b.is_ascii_digit());
    port.is_none_or(|port| digits(port) && port.parse::<u16>().is_ok_and(|port| port != 0))
        && match address {
            Some(address) => address.parse::<Ipv6Addr>().is_ok(),
            None => host.split('.').all(is_part),
        }
}

/// Overí text z poľa pre odkazy alebo domovskú stránku.
pub(crate) fn check(what: Named, text: &str) -> Result<(), String> {
    if what == Named::Links {
        return Links::parse(text).map(|_| ()).map_err(|wrong| wrong.text);
    }
    check_address(text).map_err(|problem| {
        let mut letters = problem.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).chain(['.']).collect()
    })
}

/// Stav miesta po nastavení. Bez textu ostáva dnešný.
pub(crate) fn goal(what: Named, text: Option<&str>, now: &State) -> Option<State> {
    let fits = matches!(
        now,
        State::Registry(None | Some(RegistryData::String(_))) | State::File(_)
    );
    let Some(text) = text else {
        return fits.then(|| now.clone());
    };
    Some(match (what, now) {
        (Named::Links, State::Registry(_)) if fits => {
            let links = Links::parse(text).ok()?;
            State::Registry(Some(RegistryData::String(links.policy())))
        }
        (Named::Homepage, State::Registry(_)) if fits => {
            State::Registry(Some(RegistryData::String(text.to_owned())))
        }
        (Named::Homepage, State::File(now)) => {
            State::File(Some(with_homepage(now.as_deref(), text)?))
        }
        _ => return None,
    })
}

/// Čo sa v počiatočných nastaveniach mení: časť súboru, názov a údaj. Stránka sa otvorí pri štarte aj
/// tlačidlom, ktoré sa kvôli nej ukáže.
fn startup_page(address: &str) -> [(&'static str, &'static str, Value); 5] {
    [
        ("", "homepage", json!(address)),
        ("", "homepage_is_newtabpage", json!(false)),
        ("browser", "show_home_button", json!(true)),
        ("session", "restore_on_startup", json!(4)),
        ("session", "startup_urls", json!([address])),
    ]
}

/// Počiatočné nastavenia zo súboru. Inštalátor Chrome pred ne píše značku kódovania, tá do JSON nepatrí.
fn preferences(file: &str) -> Option<Map<String, Value>> {
    serde_json::from_str(file.trim_start_matches('\u{feff}')).ok()
}

/// Súbor doplnený o domovskú stránku. `None`, keď to nie sú počiatočné nastavenia prehliadača.
fn with_homepage(file: Option<&str>, address: &str) -> Option<String> {
    let mut root = file.map_or_else(|| Some(Map::new()), preferences)?;
    for (part, name, data) in startup_page(address) {
        let place = match part {
            "" => &mut root,
            part => {
                let part = root.entry(part).or_insert_with(|| json!({}));
                part.as_object_mut()?
            }
        };
        place.insert(name.to_owned(), data);
    }
    serde_json::to_string_pretty(&root).ok()
}

/// Či na mieste už je niečo iné, než tam patrí. Súbor smie mať iné nastavenia, iba nie domovskú stránku.
fn is_taken(operation: &Operation, now: &State) -> bool {
    match (now, operation) {
        (State::Registry(None) | State::File(None), _) => false,
        (
            State::File(Some(file)),
            Operation::Browser(BrowserOperation {
                text: Some(text), ..
            }),
        ) => {
            let root = preferences(file).unwrap_or_default();
            let differs = |(part, name, data): (&str, &str, Value)| {
                let own = match part {
                    "" => root.get(name),
                    part => root.get(part).and_then(|part| part.get(name)),
                };
                own.is_some_and(|own| *own != data)
            };
            // Ani súbor, ktorý sa doplniť nedá, sa neprepíše.
            operation.goal(now).is_none() || startup_page(text).into_iter().any(differs)
        }
        _ => operation.goal(now).as_ref() != Some(now),
    }
}

impl Named {
    /// Či ide o odkazy alebo domovskú stránku, ktoré sa zapisujú do viacerých prehliadačov.
    pub fn is_in_browsers(self) -> bool {
        matches!(self, Self::Links | Self::Homepage)
    }
}

/// Čo vypĺňa človek a ktorého prehliadača sa to týka.
fn filled(operation: &Operation) -> Option<(Named, &Option<String>)> {
    match operation {
        Operation::Text(TextOperation { name, text, .. })
        | Operation::Browser(BrowserOperation { name, text, .. }) => {
            name.is_in_browsers().then_some((*name, text))
        }
        _ => None,
    }
}

impl Setting {
    /// Či dopĺňa súbor vedľa programu. Taká voľba ide až po programoch, ktoré v tom istom behu pribudnú.
    pub fn follows_programs(&self) -> bool {
        let mut places = self.operations.iter().filter_map(Operation::place);
        places.any(|place| matches!(place, Place::InitialPreferences(_)))
    }

    /// Ktoré operácie sa vynechajú, lebo to isté už v počítači určil niekto iný, napríklad jeho správca.
    /// Prehliadač, ktorému odkazy alebo stránku dal niekto iný, sa nechá tak celý. Zoznam je v poradí
    /// operácií, pri inej voľbe prázdny.
    pub(crate) fn taken(&self, system: &dyn System) -> Vec<Option<String>> {
        let Some((what, Some(text))) = self.operations.iter().find_map(filled) else {
            return Vec::new();
        };
        let replace = what == Named::Links && Links::parse(text).is_ok_and(|links| links.replace);
        let judge = |operation: &Operation, place: &Place| match system.read(place) {
            Ok(Reading::Found(now)) => {
                (!replace && is_taken(operation, &now) && !system.is_own(place, &now))
                    .then_some("už to určil niekto iný, ZORA to nechá tak")
            }
            Err(SystemError::UnexpectedType) => {
                Some("je tam údaj, ktorý by ZORA nevedela vrátiť, preto ho nechá tak")
            }
            _ => None,
        };
        let main = Browser::ALL.map(|browser| {
            let place = place(what, browser);
            let mut own = self.operations.iter().filter(|own| filled(own).is_some());
            let own = own.find(|own| own.place().as_ref() == Some(&place))?;
            Some((browser, name(&place, None), judge(own, &place)?))
        });
        let reasons = self.operations.iter().map(|operation| {
            let place = operation.place()?;
            let browser = Browser::of(&place);
            let whole = main
                .iter()
                .flatten()
                .find(|(own, ..)| Some(*own) == browser);
            let (name, why) = match whole {
                Some((_, name, why)) => (name.clone(), *why),
                None => (name(&place, Some(operation)), judge(operation, &place)?),
            };
            Some(format!("{name}: {why}"))
        });
        reasons.collect()
    }
}

/// Odkazy v podobe pre prehliadač, aj cudzie: názov priečinka, názvy a adresy. `None`, keď to nie je
/// zoznam odkazov.
fn read(policy: &str) -> Option<(String, Vec<[String; 2]>)> {
    fn collect(items: &[Value], folder: &mut String, links: &mut Vec<[String; 2]>) {
        for item in items {
            let text = |name| item.get(name).and_then(Value::as_str).unwrap_or_default();
            if let Some(name) = item.get("toplevel_name").and_then(Value::as_str) {
                name.clone_into(folder);
            } else if let Some(children) = item.get("children").and_then(Value::as_array) {
                collect(children, folder, links);
            } else {
                links.push(["name", "url"].map(|name| text(name).to_owned()));
            }
        }
    }
    let items: Vec<Value> = serde_json::from_str(policy).ok()?;
    let (mut folder, mut links) = (String::new(), Vec::new());
    collect(&items, &mut folder, &mut links);
    Some((folder, links))
}

/// Domovská stránka, ktorú tento stav znamená.
fn homepage(state: &State) -> Option<String> {
    match state {
        State::Registry(Some(RegistryData::String(address))) => Some(address.clone()),
        State::File(Some(file)) => Some(preferences(file)?.get("homepage")?.as_str()?.to_owned()),
        _ => None,
    }
}

/// Stav slovami. Z odkazov iba ich počet, tieto slová idú aj do záznamu.
pub(crate) fn describe(what: Named, state: &State) -> String {
    let links = match (what, state) {
        (Named::Homepage, state) => {
            return homepage(state).unwrap_or_else(|| "nenastavená".to_owned());
        }
        (_, State::Registry(Some(RegistryData::String(policy)))) => read(policy),
        (_, State::Registry(None)) => return "žiadne".to_owned(),
        _ => None,
    };
    links.map_or_else(
        || "iný údaj".to_owned(),
        |(_, links)| count(links.len(), ["odkaz", "odkazy", "odkazov"]),
    )
}

/// Domovská stránka bez adresy, na záznam pre človeka.
pub(crate) fn private(state: &State) -> &'static str {
    if homepage(state).is_some() {
        "vlastná adresa"
    } else {
        "nenastavená"
    }
}

/// Čo by z odkazov a domovskej stránky prezradil text chyby: adresy a dlhšie názvy. Krátky názov by
/// zmizol aj z viet programu.
pub fn secrets(place: &Place, state: &State) -> Vec<String> {
    let Some((what, _)) = at(place) else {
        return Vec::new();
    };
    let (links, homepage) = match (what, state) {
        (Named::Homepage, state) => (None, homepage(state)),
        (_, State::Registry(Some(RegistryData::String(policy)))) => (read(policy), None),
        _ => (None, None),
    };
    let links = links.into_iter().flat_map(|(folder, links)| {
        let names = links.into_iter().flatten();
        [folder].into_iter().chain(names)
    });
    let all = links.chain(homepage);
    all.filter(|text| text.chars().count() > 3).collect()
}

/// Stav, ktorý by z textu vznikol v registri; `None` pri názvoch, tie do prehliadača nepatria.
pub fn typed_state(what: Named, text: &str) -> Option<State> {
    what.is_in_browsers()
        .then(|| goal(what, Some(text), &State::Registry(None)))?
}

/// Texty z napísaného zoznamu odkazov, aj keď v ňom je chyba. Pri inom texte žiadne.
pub fn typed_links(text: &str) -> Vec<String> {
    let links: Option<Links> = serde_json::from_str(text).ok();
    let links = links.into_iter().flat_map(|links| {
        let list = links.list.into_iter();
        let list = list.flat_map(|link| [link.name, link.address]);
        [links.folder].into_iter().chain(list)
    });
    links.collect()
}

/// Čo je v prehliadačoch dnes, aj s názvami odkazov. Je to iba pre okno, do záznamu to nepatrí.
pub fn today(system: &dyn System, what: Named) -> Option<String> {
    let mut found: Vec<(String, Vec<&str>)> = Vec::new();
    for browser in Browser::ALL {
        let Ok(Reading::Found(state)) = system.read(&place(what, browser)) else {
            continue;
        };
        let text = match (what, &state) {
            (Named::Homepage, state) => homepage(state),
            (_, State::Registry(Some(RegistryData::String(policy)))) => {
                read(policy).map(|(folder, links)| shown(&folder, &links))
            }
            _ => None,
        };
        let Some(text) = text else { continue };
        match found.iter_mut().find(|(same, _)| *same == text) {
            Some((_, browsers)) => browsers.push(browser.name()),
            None => found.push((text, vec![browser.name()])),
        }
    }
    let lines = found.iter();
    let lines = lines.map(|(text, browsers)| format!("{}: {text}", browsers.join(", ")));
    let lines: Vec<String> = lines.collect();
    (!lines.is_empty()).then(|| lines.join("; "))
}

fn shown(folder: &str, links: &[[String; 2]]) -> String {
    let names = links.iter().take(MAX_SHOWN).map(|[name, _]| name.as_str());
    let names: Vec<&str> = names.collect();
    let more = links.len() - names.len();
    let more = if more > 0 {
        format!(" a ďalšie ({more})")
    } else {
        String::new()
    };
    let text: String = format!("priečinok „{folder}“ – {}{more}", names.join(", "));
    text.replace(is_invisible, " ")
}
