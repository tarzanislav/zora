//! Procesy: čo vzniklo, čo skončilo a ktoré patria ZORE. Zapíše sa iba názov, názov rodiča, trvanie a kód.

use std::collections::BTreeMap;

use crate::output::lasted;
use crate::text::Cleaner;
use crate::watch::World;

/// Otázka Windows na povolenie a inštalátor Windows.
const CONSENT: &str = "consent.exe";
const INSTALLER: &str = "msiexec.exe";

/// Jeden proces zo zoznamu Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    /// Číslo.
    pub id: u32,
    /// Číslo toho, kto ho spustil.
    pub parent: u32,
    /// Názov súboru.
    pub name: String,
}

/// Čo je proces pre ZORU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Okno alebo beh bez otázok.
    Zora,
    /// Skrytá časť s právami správcu.
    Helper,
    /// Spustila ho skrytá časť, teda inštalátor alebo odinštalátor.
    Installer,
    /// Pomocný proces okna, napríklad WebView2.
    Part,
    /// Ďalší Dohľad, ktorý čaká, či tento neskončí.
    Watch,
    /// Windows sa pýta na povolenie.
    Consent,
    /// Inštalátor Windows.
    Msi,
    /// Čokoľvek iné.
    Other,
}

#[derive(Debug, Clone)]
struct Known {
    /// Názov od Windows a jeho podoba, ktorá sa smie zapísať.
    file: String,
    name: String,
    parent: u32,
    parent_name: String,
    kind: Kind,
    /// Kedy sa objavil, podľa času od štartu Windows. Proces, ktorý už bežal, ho nemá.
    since: Option<u64>,
}

/// Správa o procese.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    /// Číslo procesu.
    pub id: u32,
    /// Čo je pre ZORU.
    pub kind: Kind,
    /// Či vznikol; inak skončil.
    pub started: bool,
    /// Podľa čoho sa pozná opakovanie.
    pub name: String,
    /// Text riadka.
    pub text: String,
    /// Kód konca, ak ho Windows povedal.
    pub code: Option<u32>,
}

/// Zoznam procesov, ako ho Dohľad videl naposledy.
#[derive(Debug, Default)]
pub struct Processes {
    known: BTreeMap<u32, Known>,
    own: u32,
}

impl Processes {
    /// Prvý pohľad: čo už beží. `root` je ZORA, ktorá Dohľad spustila, `own` je Dohľad sám.
    pub fn begin(
        world: &mut dyn World,
        text: &Cleaner,
        own: u32,
        root: u32,
    ) -> Result<Self, String> {
        let mut processes = Self {
            known: BTreeMap::new(),
            own,
        };
        let list = world.processes()?;
        // Rodič má v zozname byť skôr než dieťa, preto sa ZORA hľadá prvá.
        for running in &list {
            if running.id == root {
                processes.add(world, text, running, None, Some(Kind::Zora));
            }
        }
        for running in &list {
            if !processes.known.contains_key(&running.id) && running.id != own {
                processes.add(world, text, running, None, None);
            }
        }
        Ok(processes)
    }

    /// Koľko ich beží.
    pub fn count(&self) -> usize {
        self.known.len()
    }

    /// Procesy tohto druhu.
    pub fn of(&self, kinds: &[Kind]) -> Vec<u32> {
        let own = self
            .known
            .iter()
            .filter(|(_, known)| kinds.contains(&known.kind));
        own.map(|(id, _)| *id).collect()
    }

    /// Či ešte žije okno, beh bez otázok alebo skrytá časť. Čo po sebe nechal bežať inštalátor, sa neráta.
    pub fn is_zora_alive(&self) -> bool {
        !self.of(&[Kind::Zora, Kind::Helper]).is_empty()
    }

    fn add(
        &mut self,
        world: &mut dyn World,
        text: &Cleaner,
        running: &Running,
        since: Option<u64>,
        kind: Option<Kind>,
    ) -> Kind {
        let parent = self.known.get(&running.parent);
        let parent_name = parent.map_or("neznámy proces", |parent| parent.name.as_str());
        let parent_name = parent_name.to_owned();
        let above = parent.map(|parent| parent.kind);
        let named = world.is_zora(&running.name);
        // Otvára sa iba to, čo patrí ZORE, a nové procesy, aby sa zistil kód ich konca.
        let wanted = since.is_some() || named || above.is_some_and(is_ours);
        let elevated = if wanted { world.open(running.id) } else { None };
        let kind = kind.unwrap_or_else(|| judge(above, named, elevated, &running.name));
        self.known.insert(
            running.id,
            Known {
                file: running.name.clone(),
                name: text.name(&running.name),
                parent: running.parent,
                parent_name,
                kind,
                since,
            },
        );
        kind
    }

    /// Porovná dnešný zoznam s posledným.
    pub fn look(
        &mut self,
        world: &mut dyn World,
        text: &Cleaner,
        now: u64,
    ) -> Result<Vec<News>, String> {
        let list = world.processes()?;
        let mut news = Vec::new();
        let now_running: BTreeMap<u32, &Running> =
            list.iter().map(|running| (running.id, running)).collect();
        // Číslo mohol medzitým dostať iný proces.
        let here = |id: &u32, known: &Known| {
            let running = now_running.get(id);
            running.is_some_and(|now| now.parent == known.parent && now.name == known.file)
        };
        let gone: Vec<u32> = self
            .known
            .iter()
            .filter(|(id, known)| !here(id, known))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            let code = world.close(id);
            if let Some(known) = self.known.remove(&id) {
                news.push(ended(id, known, code, now));
            }
        }
        for running in &list {
            if running.id == self.own || self.known.contains_key(&running.id) {
                continue;
            }
            let kind = self.add(world, text, running, Some(now), None);
            if let Some(known) = self.known.get(&running.id) {
                news.push(News {
                    id: running.id,
                    kind,
                    started: true,
                    name: known.name.clone(),
                    text: format!(
                        "{} (číslo {}), spustil {}{}",
                        known.name,
                        running.id,
                        known.parent_name,
                        about(kind)
                    ),
                    code: None,
                });
            }
        }
        Ok(news)
    }
}

fn ended(id: u32, known: Known, code: Option<u32>, now: u64) -> News {
    let lived = match known.since {
        Some(since) => format!("po {}", lasted(now.saturating_sub(since))),
        None => "bežal už pred Dohľadom".to_owned(),
    };
    let code_text = code.map_or_else(String::new, |code| match code {
        0..=0xffff => format!(", kód {code}"),
        _ => format!(", kód {code:#010x}"),
    });
    News {
        id,
        kind: known.kind,
        started: false,
        text: format!(
            "{} (číslo {id}), {lived}{code_text}{}",
            known.name,
            about(known.kind)
        ),
        name: known.name,
        code,
    }
}

fn is_ours(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Zora | Kind::Helper | Kind::Installer | Kind::Part
    )
}

/// Čo je proces, podľa toho, kto ho spustil a ako sa volá. Práva správcu Windows bežnému kontu
/// potvrdiť nemusí, vtedy ide práve o proces, ktorý ich má.
fn judge(above: Option<Kind>, named: bool, elevated: Option<bool>, name: &str) -> Kind {
    match above {
        // Aj Windows Installer, ak ho spustila skrytá časť.
        Some(Kind::Helper | Kind::Installer) => Kind::Installer,
        _ if name.eq_ignore_ascii_case(CONSENT) => Kind::Consent,
        _ if name.eq_ignore_ascii_case(INSTALLER) => Kind::Msi,
        Some(Kind::Zora | Kind::Part) if named => match elevated {
            Some(false) => Kind::Watch,
            _ => Kind::Helper,
        },
        Some(Kind::Zora | Kind::Part) => Kind::Part,
        _ if named => Kind::Zora,
        _ => Kind::Other,
    }
}

fn about(kind: Kind) -> &'static str {
    match kind {
        Kind::Zora => " – ZORA",
        Kind::Helper => " – skrytá časť ZORY",
        Kind::Installer => " – spustila ho skrytá časť ZORY",
        Kind::Part => " – patrí k oknu ZORY",
        Kind::Watch => " – ďalší Dohľad",
        Kind::Consent => " – Windows sa pýta na povolenie",
        Kind::Msi => " – Windows Installer",
        Kind::Other => "",
    }
}
