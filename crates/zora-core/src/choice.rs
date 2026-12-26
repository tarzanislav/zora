//! Čo si človek vybral: označenie voľby a pri niektorých aj text, ktorý napísal.
//!
//! Výber prichádza z okna aj z druhej časti programu, preto sa mu neverí: voľbu treba nájsť
//! v katalógu a text overiť. Overený text sa vloží do kópie voľby, takže ďalej sa s ňou pracuje ako
//! s ktoroukoľvek inou.

use serde::{Deserialize, Serialize};

use crate::catalog::{BrowserOperation, Operation, Setting, TextOperation};
use crate::names::clash;
use crate::startup::find;
use crate::state::required;
use crate::system::System;

/// Jedna vybraná voľba.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// Označenie voľby v katalógu.
    pub id: String,
    /// Text od človeka. Mať ho musí práve tá voľba, ktorá si ho v katalógu pýta.
    #[serde(deserialize_with = "required")]
    pub text: Option<String>,
}

impl Setting {
    /// Pole na text, ak si ho voľba pýta.
    pub fn field(&self) -> Option<&TextOperation> {
        self.operations
            .iter()
            .find_map(|operation| match operation {
                Operation::Text(field) => Some(field),
                _ => None,
            })
    }

    /// Pole a overený text, ak je vyplnený.
    pub fn text(&self) -> Option<(&TextOperation, &str)> {
        let field = self.field()?;
        Some((field, field.text.as_deref()?))
    }

    /// Voľba s vyplneným textom. Text, ktorý chýba, je navyše alebo nespĺňa pravidlá, je chyba.
    pub fn filled(&self, text: Option<&str>) -> Result<Self, String> {
        let mut setting = self.clone();
        match (setting.field(), text) {
            (None, None) => {}
            (Some(field), Some(text)) => {
                field.name.check(text)?;
                for operation in &mut setting.operations {
                    if let Operation::Text(TextOperation { text: own, .. })
                    | Operation::Browser(BrowserOperation { text: own, .. }) = operation
                    {
                        *own = Some(text.to_owned());
                    }
                }
            }
            (Some(_), None) => return Err("Najprv napíš názov.".to_owned()),
            (None, Some(_)) => return Err("K tejto voľbe text nepatrí.".to_owned()),
        }
        Ok(setting)
    }

    /// Či obe voľby nemôžu platiť naraz.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.excludes.contains(&other.id) || other.excludes.contains(&self.id)
    }

    /// Výber, z ktorého voľba vznikla.
    pub fn choice(&self) -> Choice {
        Choice {
            id: self.id.clone(),
            text: self.text().map(|(_, text)| text.to_owned()),
        }
    }
}

/// Oddelí z výberu to, čo nie je voľba katalógu: označenie sa začína na `prefix` a patrí do zoznamu `all`.
/// Neznáme alebo opakované označenie a text pri ňom sú chyba.
pub fn separate<'a, T>(
    all: &'a [T],
    prefix: &str,
    id_of: impl Fn(&T) -> &String,
    choices: Vec<Choice>,
) -> Result<(Vec<&'a T>, Vec<Choice>), String> {
    let (wanted, others): (Vec<Choice>, Vec<Choice>) =
        (choices.into_iter()).partition(|choice| choice.id.starts_with(prefix));
    let mut found: Vec<&T> = Vec::new();
    for Choice { id, text } in wanted {
        let item = all.iter().find(|item| *id_of(item) == id);
        let item = item.filter(|_| text.is_none() && found.iter().all(|own| *id_of(own) != id));
        found.push(item.ok_or_else(|| format!("{id}: ZORA to nepozná alebo je to dvakrát"))?);
    }
    Ok((found, others))
}

/// Prečo sa tieto voľby nedajú vybrať naraz, ak sa niektoré dve vylučujú.
pub fn conflict<'a>(chosen: impl IntoIterator<Item = &'a Setting>) -> Option<String> {
    let mut seen: Vec<&Setting> = Vec::new();
    chosen.into_iter().find_map(|setting| {
        let rival = seen.iter().find(|other| other.conflicts_with(setting));
        let problem = rival.map(|rival| {
            let (first, second) = (&rival.name, &setting.name);
            format!("„{first}“ a „{second}“ sa navzájom vylučujú, vyber iba jednu z nich.")
        });
        seen.push(setting);
        problem
    })
}

/// Nájde vybrané voľby a vyplní ich. Stačí jedna chyba a nevráti sa žiadna: neznáma alebo
/// opakovaná voľba, dve protichodné, zlý text, skupina s názvom počítača.
pub fn choose(
    system: &dyn System,
    catalog: &[Setting],
    choices: &[Choice],
) -> Result<Vec<Setting>, String> {
    let mut chosen: Vec<Setting> = Vec::new();
    for Choice { id, text } in choices {
        let setting = find(catalog, id);
        let setting = setting.ok_or_else(|| format!("Voľba {id} v katalógu nie je"))?;
        if chosen.iter().any(|other| other.id == *id) {
            return Err(format!("Voľba {id} je uvedená dvakrát"));
        }
        let filled = setting.filled(text.as_deref());
        chosen.push(filled.map_err(|problem| format!("{}: {problem}", setting.name))?);
    }
    for setting in &chosen {
        if let Some(problem) = clash(system, setting, &chosen) {
            return Err(format!("{}: {problem}", setting.name));
        }
    }
    if let Some(problem) = conflict(&chosen) {
        return Err(problem);
    }
    Ok(chosen)
}
