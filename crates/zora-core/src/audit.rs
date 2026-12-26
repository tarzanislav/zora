//! Návrh pre tento počítač: čo nastaviť, čo urobiť mimo ZORY a čo nie. Každá rada má dôvod.
//!
//! Sú to čisté pravidlá nad zistenými faktami, nič nečítajú ani nemenia. Chýbajúci údaj znamená, že
//! ZORA neodporučí nič.

use serde::{Deserialize, Serialize};

use crate::computer::{Computer, GB, Strength, days, listed, names};
use crate::describe::count;
use crate::plan::{NotApplicable, PlanItem, Status};
use crate::templates::{Templates, Verdict};

/// Menej voľného miesta na disku s Windows už prekáža aktualizáciám.
const LOW_SPACE: u64 = 20 * GB;
/// Po toľkých dňoch pomôže reštart: aktualizácie sa dokončia a programy uvoľnia pamäť.
const LONG_UPTIME: u32 = 14;
/// Od koľkých programov po štarte sa ich oplatí prejsť, na slabšom počítači a inde.
const MANY_PROGRAMS: [usize; 2] = [5, 10];
/// Koľko programov po štarte sa vymenuje.
const SHOWN_PROGRAMS: usize = 8;
/// Pod toľkými percentami pôvodnej kapacity batéria citeľne nevydrží.
const WORN_BATTERY: u8 = 60;

/// Miesto v Nastaveniach Windows, ktoré vie ZORA otvoriť. Iné nepozná.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    /// Voliteľné aktualizácie, medzi nimi aj ovládače.
    OptionalUpdates,
    /// Čo zaberá miesto na disku.
    Storage,
    /// Programy po štarte.
    StartupApps,
    /// Predvolený prehliadač: stránka Chrome. Zmeniť ho Windows dovolí iba človeku.
    DefaultChrome,
    /// To isté pre Edge.
    DefaultEdge,
    /// To isté pre Firefox.
    DefaultFirefox,
}

/// Jedna rada: čo a prečo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Advice {
    /// Čo urobiť alebo ktorých volieb sa týka.
    pub what: String,
    /// Dôvod. Pokračuje po slove „lebo“.
    pub why: String,
    /// Kde sa to robí, ak to nerobí ZORA.
    pub page: Option<Page>,
}

/// Čo jedna šablóna navrhuje tomuto počítaču.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Proposal {
    /// Názov šablóny.
    pub name: String,
    /// Komu poslúži.
    pub description: String,
    /// Či je to šablóna, ktorú ZORA odporúča.
    pub recommended: bool,
    /// Čo ešte treba nastaviť.
    pub set: Vec<Advice>,
    /// Čo ZORA nenavrhuje.
    pub leave: Vec<Advice>,
    /// Koľko volieb zo šablóny už platí.
    pub done: usize,
    /// Výber podľa návrhu: označenie voľby a či má byť zaškrtnutá. Voľby, do ktorých sa píše, v ňom
    /// nie sú.
    pub picks: Vec<(String, bool)>,
}

/// Celý návrh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Audit {
    /// Čo je to za počítač a ktorá šablóna sa naň hodí.
    pub summary: String,
    /// Všetky šablóny, aby si človek mohol vybrať aj inú.
    pub proposals: Vec<Proposal>,
    /// Čo má človek urobiť sám.
    pub advice: Vec<Advice>,
}

/// Rozhodnutie o voľbe podľa počítača a jeho dôvod.
type Decide = fn(&Computer) -> (bool, &'static str);

/// Voľby, o ktorých rozhoduje počítač, nie šablóna.
pub const BY_COMPUTER: &[(&str, Decide)] = &[
    ("pocitac.sluzby-telefonu", |computer| {
        match (computer.portable, computer.wifi) {
            (Some(false), Some(false)) => (true, "stolný počítač bez Wi-Fi internet nedelí"),
            (Some(true), _) | (_, Some(true)) => (false, "mobilný hotspot sa môže hodiť"),
            _ => (false, "sa nedá zistiť, či je to notebook alebo má Wi-Fi"),
        }
    }),
    ("pocitac.veko-tlacidlo", |computer| {
        match computer.portable {
            Some(true) => (
                true,
                "zatvorený notebook v sieti prácu dokončí a potom zaspí",
            ),
            Some(false) => (false, "stolný počítač veko nemá"),
            None => (false, "sa nedá zistiť, či je to notebook"),
        }
    }),
    ("pocitac.usb-bez-uspavania", |computer| {
        match computer.portable {
            Some(false) => (
                true,
                "stolnému počítaču úspora takmer nič nedá a zariadenia sa nebudú odpájať",
            ),
            Some(true) => (
                false,
                "notebook tým šetrí; zaškrtni ju, iba ak sa ti zariadenia USB odpájajú",
            ),
            None => (false, "sa nedá zistiť, či je to notebook"),
        }
    }),
    ("pocitac.pci-bez-uspory", |computer| {
        match computer.portable {
            Some(false) => (
                true,
                "výkonnému stolnému počítaču pár wattov neprekáža a karty budú stále pripravené",
            ),
            Some(true) => (false, "notebook by sa zbytočne zohrieval"),
            None => (false, "sa nedá zistiť, či je to notebook"),
        }
    }),
    ("pocitac.bez-smb1", |computer| match computer.smb1_used {
        Some(false) => (
            true,
            "je to starý protokol so známymi slabinami a nenašla sa stopa, že by ho niečo používalo",
        ),
        Some(true) => (
            false,
            "niečo ho ešte môže používať; pri voľbe uvidíš čo a rozhodneš sa sám",
        ),
        None => (false, "sa nedá zistiť, či ho ešte niečo nepoužíva"),
    }),
];

type Rule = fn(&Computer) -> Option<Advice>;

/// Čo má človek urobiť sám, od najdôležitejšieho.
const RULES: &[Rule] = &[
    restart, space, devices, graphics, drive, memory, startup, battery,
];

/// Zostaví návrh. `items` je zistený stav všetkých volieb katalógu.
pub fn audit(computer: &Computer, items: &[PlanItem<'_>], templates: &Templates) -> Audit {
    let recommended = recommended(computer);
    let own = templates.templates.iter();
    let proposals = own.map(|template| {
        let mut proposal = Proposal {
            name: template.name.clone(),
            description: template.description.clone(),
            recommended: recommended == Some(template.computer),
            set: Vec::new(),
            leave: Vec::new(),
            done: 0,
            picks: Vec::new(),
        };
        for item in items {
            let setting = item.setting;
            let verdict = templates.verdicts(template, &setting.id).pop();
            let (take, why) = match verdict {
                Some(Verdict::Take(why)) => (true, why),
                Some(Verdict::Leave(why)) => (false, why),
                Some(Verdict::ByComputer) | None => decide(&setting.id, computer),
            };
            let known = !matches!(item.status, Status::Unknown(_));
            if !setting.is_blank() {
                proposal.picks.push((setting.id.clone(), take && known));
            }
            // Pri tom, čo už platí, sa o počítači rozhodovať netreba.
            let settled = take || verdict == Some(Verdict::ByComputer);
            if settled && item.status == Status::AlreadySet {
                proposal.done += 1;
                continue;
            }
            let obstacle = obstacle(&item.status).filter(|_| take);
            let list = if take && obstacle.is_none() {
                &mut proposal.set
            } else {
                &mut proposal.leave
            };
            add(list, &setting.name, obstacle.as_deref().unwrap_or(why));
        }
        proposal.leave.extend(drivers(computer));
        proposal
    });
    let proposals: Vec<_> = proposals.collect();
    let own = proposals.iter().find(|own| own.recommended);
    let advised = own.map_or(
        "Všetko sa zistiť nedalo, šablónu si preto vyber sám.".to_owned(),
        |own| format!("Hodí sa naň šablóna „{}“.", own.name),
    );
    Audit {
        summary: format!("{} {advised}", computer.verdict()),
        proposals,
        advice: RULES.iter().filter_map(|rule| rule(computer)).collect(),
    }
}

/// Aká šablóna sa na počítač hodí. Na slabší stačí jeden slabý údaj, inak treba poznať všetky.
fn recommended(computer: &Computer) -> Option<Strength> {
    let (strength, _) = computer.strength()?;
    let whole = computer.memory.and(computer.cores).and(computer.solid);
    (strength == Strength::Weaker || whole.is_some()).then_some(strength)
}

fn decide(id: &str, computer: &Computer) -> (bool, &'static str) {
    let rule = BY_COMPUTER.iter().find(|(own, _)| *own == id);
    rule.map_or(
        (false, "o tejto voľbe ZORA rozhodnúť nevie"),
        |(_, rule)| rule(computer),
    )
}

/// Prečo sa voľba na tomto počítači nastaviť nedá.
fn obstacle(status: &Status) -> Option<String> {
    Some(match status {
        Status::Change(_) | Status::AlreadySet => return None,
        Status::NotApplicable(NotApplicable::Edition(Some(edition))) => {
            format!("edícia Windows {edition} to nepodporuje")
        }
        Status::NotApplicable(NotApplicable::Edition(None)) => {
            "táto edícia Windows to nepodporuje".to_owned()
        }
        Status::NotApplicable(reason) => reason.to_string(),
        Status::Unknown(reason) => format!("sa nedá zistiť, čo platí dnes: {reason}"),
    })
}

/// Pridá voľbu; tie, ktoré majú rovnaký dôvod, sú spolu.
fn add(list: &mut Vec<Advice>, name: &str, why: &str) {
    match list.iter_mut().find(|own| own.why == why) {
        Some(own) => own.what += &format!(", {name}"),
        None => list.push(advice(name, why.to_owned(), None)),
    }
}

fn advice(what: impl Into<String>, why: impl Into<String>, page: Option<Page>) -> Advice {
    Advice {
        what: what.into(),
        why: why.into(),
        page,
    }
}

fn restart(computer: &Computer) -> Option<Advice> {
    let why = if computer.restart == Some(true) {
        "Windows naň čaká a časť zmien dovtedy neplatí".to_owned()
    } else {
        let long = computer.uptime_days.filter(|days| *days >= LONG_UPTIME)?;
        let days = days(long);
        format!("beží bez neho už {days}; obyčajné vypnutie sa rátať nemusí")
    };
    Some(advice("Reštartuj počítač", why, None))
}

fn space(computer: &Computer) -> Option<Advice> {
    let (_, free) = computer.disk.filter(|(_, free)| *free < LOW_SPACE)?;
    let why = format!(
        "voľných je iba {} GB a Windows potrebuje miesto na aktualizácie",
        free / GB
    );
    Some(advice("Uvoľni miesto na disku", why, Some(Page::Storage)))
}

fn devices(computer: &Computer) -> Option<Advice> {
    let faulty = computer.devices.as_ref().filter(|all| !all.is_empty())?;
    let what = if faulty.len() == 1 {
        "Skontroluj zariadenie"
    } else {
        "Skontroluj zariadenia"
    };
    let why = "Windows hlási chybu. Ovládač môže byť medzi voliteľnými aktualizáciami; ak tam nie je, \
               ber ho iba zo stránky výrobcu počítača";
    let what = format!("{what}: {}", names(faulty));
    Some(advice(what, why, Some(Page::OptionalUpdates)))
}

fn graphics(computer: &Computer) -> Option<Advice> {
    computer.basic_graphics.filter(|basic| *basic)?;
    Some(advice(
        "Doplň ovládač grafiky",
        "obraz kreslí iba základný adaptér Microsoftu, ktorý grafickú kartu nevyužije",
        Some(Page::OptionalUpdates),
    ))
}

fn drive(computer: &Computer) -> Option<Advice> {
    computer.solid.filter(|solid| !solid)?;
    Some(advice(
        "Zváž disk SSD",
        "pevný disk brzdí tento počítač najviac a žiadne nastavenie ho nenahradí",
        None,
    ))
}

fn memory(computer: &Computer) -> Option<Advice> {
    let gb = computer.memory_gb().filter(|gb| *gb <= 4)?;
    let why = format!("{gb} GB sa rýchlo zaplní a počítač potom odkladá údaje na disk");
    Some(advice("Zváž viac pamäte", why, None))
}

fn startup(computer: &Computer) -> Option<Advice> {
    let programs = computer.startup.as_ref()?;
    let shown = |names: &[String]| {
        let shown = names.iter().take(SHOWN_PROGRAMS).cloned().collect();
        listed(shown, names.len())
    };
    let weaker = matches!(computer.strength(), Some((Strength::Weaker, _)));
    let [few, many] = MANY_PROGRAMS;
    let needless = &computer.needless;
    let why = if programs.len() >= if weaker { few } else { many } {
        let amount = count(programs.len(), ["program", "programy", "programov"]);
        let what = if needless.is_empty() {
            format!("{}. Vypni tie, ktoré nepoužívaš", shown(programs))
        } else {
            format!("{}. Navrhujem vypnúť: {}", shown(programs), shown(needless))
        };
        format!("sa ich samo spúšťa veľa ({amount}): {what}")
    } else if !needless.is_empty() {
        format!(
            "tieto stačí otvoriť, keď ich potrebuješ: {}",
            shown(needless)
        )
    } else {
        return None;
    };
    let page = Some(Page::StartupApps);
    Some(advice("Prejdi si programy po štarte", why, page))
}

fn battery(computer: &Computer) -> Option<Advice> {
    let health = computer.battery_health.filter(|n| *n < WORN_BATTERY)?;
    let why = format!("z pôvodnej kapacity jej ostalo iba {health} %");
    Some(advice("Zváž novú batériu", why, None))
}

/// Keď všetko funguje, ovládače sa meniť nemajú. Či by iný bol lepší, sa z počítača zistiť nedá.
fn drivers(computer: &Computer) -> Option<Advice> {
    let fine = computer.devices.as_ref()?.is_empty() && !computer.basic_graphics?;
    fine.then(|| {
        advice(
            "Ovládače nechaj tak",
            "všetky zariadenia fungujú a novší ovládač nemusí byť lepší",
            None,
        )
    })
}
