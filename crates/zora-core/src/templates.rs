//! Šablóny: ktoré voľby sa hodia na slabý, kancelársky a výkonný počítač a prečo.
//!
//! Sú to údaje zabudované do programu, rovnako ako katalóg. Šablóna sa skladá zo spoločného základu
//! a rozdielov. Vkus a osobné údaje do nej nepatria, preto sú v zozname `outside`; každá voľba
//! katalógu tak má pri každej šablóne práve jedno miesto a na novú sa nedá zabudnúť.

use serde::Deserialize;

use crate::audit::BY_COMPUTER;
use crate::catalog::{FORMAT, Problem, Setting, check_text};
use crate::computer::Strength;

/// Súbor so šablónami zabudovaný do programu: cesta v repozitári a obsah.
pub const EMBEDDED: (&str, &str) = (
    "catalog/sablony.json",
    include_str!("../../../catalog/sablony.json"),
);

const MAX_NAME: usize = 40;
const MAX_TEXT: usize = 200;

/// Celý súbor.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Templates {
    /// Verzia formátu, rovnaká ako pri katalógu.
    pub format: u32,
    /// Základ, ktorý majú všetky šablóny.
    pub base: Vec<Reason>,
    /// Pre každú silu počítača jedna.
    pub templates: Vec<Template>,
    /// Čo si človek vyberá vždy sám.
    pub outside: Vec<Reason>,
}

/// Jedna šablóna: v čom sa líši od základu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    /// Pre aký počítač je.
    pub computer: Strength,
    /// Názov.
    pub name: String,
    /// Krátko, komu poslúži a čo od nej čakať.
    pub description: String,
    /// Čo pridáva k základu.
    pub add: Vec<Reason>,
    /// O čom rozhodne až konkrétny počítač, pozri [`BY_COMPUTER`].
    pub by_computer: Vec<String>,
    /// Čo do nej nepatrí.
    pub leave: Vec<Reason>,
}

/// Voľby a spoločný dôvod. Pokračuje po slove „lebo“.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    /// Označenia volieb.
    pub ids: Vec<String>,
    /// Prečo.
    pub why: String,
}

/// Čo šablóna hovorí o voľbe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict<'a> {
    /// Patrí do nej.
    Take(&'a str),
    /// Rozhodne počítač.
    ByComputer,
    /// Nepatrí do nej.
    Leave(&'a str),
}

impl Templates {
    /// Čo šablóna hovorí o voľbe. V overenom súbore je to pri každej voľbe katalógu práve jedna vec.
    pub(crate) fn verdicts<'a>(&'a self, template: &'a Template, id: &str) -> Vec<Verdict<'a>> {
        let parts = [
            (&self.base, true),
            (&template.add, true),
            (&template.leave, false),
            (&self.outside, false),
        ];
        let mut found = Vec::new();
        for (reasons, take) in parts {
            for reason in reasons.iter().filter(|r| r.ids.iter().any(|own| own == id)) {
                found.push(if take {
                    Verdict::Take(&reason.why)
                } else {
                    Verdict::Leave(&reason.why)
                });
            }
        }
        if template.by_computer.iter().any(|own| own == id) {
            found.push(Verdict::ByComputer);
        }
        found
    }
}

/// Prečíta a overí šablóny. Vráti ich, iba keď je v poriadku všetko.
pub fn load(file: &str, text: &str, catalog: &[Setting]) -> Result<Templates, Vec<Problem>> {
    let problem = |line, setting: Option<&str>, message| Problem {
        file: file.to_owned(),
        setting: setting.map(ToOwned::to_owned),
        line,
        message,
    };
    let templates: Templates = serde_json::from_str(text).map_err(|error| {
        let message = format!("súbor sa nedá prečítať: {error}");
        vec![problem(Some(error.line()), None, message)]
    })?;
    let mut problems = Vec::new();
    for message in check(&templates) {
        problems.push(problem(None, None, message));
    }
    for (id, message) in check_ids(&templates, catalog) {
        problems.push(problem(None, Some(id), message));
    }
    if problems.is_empty() {
        Ok(templates)
    } else {
        Err(problems)
    }
}

/// Šablóny zabudované v tomto programe.
pub fn embedded(catalog: &[Setting]) -> Result<Templates, Vec<Problem>> {
    load(EMBEDDED.0, EMBEDDED.1, catalog)
}

fn check(templates: &Templates) -> Vec<String> {
    let mut out = Vec::new();
    if templates.format != FORMAT {
        out.push(format!("neznáma verzia formátu {}", templates.format));
    }
    for strength in [Strength::Weaker, Strength::Ordinary, Strength::Strong] {
        let all = templates.templates.iter();
        if all.filter(|own| own.computer == strength).count() != 1 {
            out.push(format!(
                "pre počítač {strength:?} má byť práve jedna šablóna"
            ));
        }
    }
    for template in &templates.templates {
        check_text("názov šablóny", &template.name, MAX_NAME, &mut out);
        check_text("opis šablóny", &template.description, MAX_TEXT, &mut out);
    }
    for Reason { ids, why } in reasons(templates) {
        check_text("dôvod", why, MAX_TEXT, &mut out);
        if why.ends_with('.') || ids.is_empty() {
            out.push(format!(
                "dôvod „{why}“ má byť bez bodky na konci a mať aspoň jednu voľbu"
            ));
        }
    }
    out
}

fn reasons(templates: &Templates) -> impl Iterator<Item = &Reason> {
    let all = templates.templates.iter();
    let own = all.flat_map(|template| template.add.iter().chain(&template.leave));
    templates.base.iter().chain(own).chain(&templates.outside)
}

/// Každá voľba katalógu má v každej šablóne práve jedno miesto a každé označenie je v katalógu.
fn check_ids<'a>(templates: &'a Templates, catalog: &'a [Setting]) -> Vec<(&'a str, String)> {
    let mut out = Vec::new();
    let by_computer = templates.templates.iter().flat_map(|own| &own.by_computer);
    let ids = reasons(templates).flat_map(|reason| &reason.ids);
    for id in ids.chain(by_computer) {
        if catalog.iter().all(|setting| setting.id != *id) {
            out.push((id.as_str(), "voľba v katalógu nie je".to_owned()));
        }
    }
    for template in &templates.templates {
        let name = &template.name;
        let mut taken: Vec<&Setting> = Vec::new();
        for setting in catalog {
            let id = setting.id.as_str();
            let mut problem = |text: &str| out.push((id, format!("{name}: {text}")));
            let verdicts = templates.verdicts(template, id);
            let [verdict] = verdicts[..] else {
                problem(if verdicts.is_empty() {
                    "voľbe chýba miesto, patrí do šablóny, vedľa nej alebo medzi „outside“"
                } else {
                    "voľba je tu viackrát"
                });
                continue;
            };
            if verdict == Verdict::ByComputer && BY_COMPUTER.iter().all(|(own, _)| *own != id) {
                problem("o voľbe nemá podľa čoho rozhodnúť počítač");
            }
            if matches!(verdict, Verdict::Leave(_)) {
                continue;
            }
            if setting.is_blank() || setting.weakens_security {
                problem("voľba s textom ani voľba, ktorá oslabuje bezpečnosť, sem nepatrí");
            }
            if let Some(rival) = taken.iter().find(|other| other.conflicts_with(setting)) {
                problem(&format!("voľba sa vylučuje s „{}“", rival.id));
            }
            taken.push(setting);
        }
    }
    out
}
