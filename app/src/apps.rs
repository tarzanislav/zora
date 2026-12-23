//! Upratovanie Windows v okne: ako sa aplikácie ukážu, ako dopadlo ich odobratie a čo sa dá vrátiť.
//!
//! Všetko sa týka iba prihláseného konta, skrytá časť s tým nemá nič spoločné. Záznam o odobratých
//! aplikáciách je oddelený od „Vrátiť zmeny“, pozri [`zora_core::apps`].

use std::path::Path;

use zora_core::apps::{App, Item, PREFIX, Packages, Removal, Removed, Return, outlook};
use zora_core::audit::Advice;

use crate::run::UndoPlan;
use crate::view::{ChangeView, Finding, GroupView, Kind, SettingView};

const GROUP: &str = "Upratovanie Windows";
/// Čo povie okno o prvej úrovni. Ďalšie ešte nie sú.
const LITE: &str = "Úroveň Lite. Zmiznú hry a aplikácie, ktoré si si nevybral. Týka sa to iba \
                    tvojho konta a ZORA ich vie vrátiť. Rýchlejší počítač nebude, iba prehľadnejší.";

/// Čo na upratovanie treba.
#[derive(Clone, Copy)]
pub struct Cleanup<'a> {
    /// Zabudovaný zoznam.
    pub apps: &'a [App],
    /// Balíky prihláseného konta.
    pub packages: &'a dyn Packages,
    /// Prečo ZORA na konte nič nezmení, ak nezmení.
    pub problem: Option<&'static str>,
}

/// Skupina v zozname volieb.
pub fn group(apps: &[App]) -> Option<GroupView> {
    (!apps.is_empty()).then(|| GroupView {
        name: GROUP.to_owned(),
        settings: apps.iter().map(view).collect(),
        programs: false,
        cleanup: Some(LITE),
    })
}

fn view(app: &App) -> SettingView {
    SettingView {
        id: app.id.clone(),
        name: app.name.clone(),
        recommended: false,
        description: app.description.clone(),
        side_effect: app.loses.clone(),
        notes: Vec::new(),
        facts: vec![
            ("Dá sa vrátiť", "aplikácia áno, jej údaje nie".to_owned()),
            ("Miesto na disku", "spravidla sa neuvoľní".to_owned()),
            ("Práva správcu", "nie".to_owned()),
        ],
        technical: vec![app.family.clone()],
        computer: false,
        takes_effect: None,
        field: None,
        drive: None,
    }
}

fn change(from: &str, to: &str) -> Vec<ChangeView> {
    vec![ChangeView {
        name: "aplikácia".to_owned(),
        from: from.to_owned(),
        to: to.to_owned(),
        private: None,
    }]
}

/// Či aplikácia v konte je a či sa po odobratí bude dať vrátiť. Iba číta.
pub fn preview(app: &App, cleanup: &Cleanup<'_>) -> Finding {
    let id = &app.id;
    match cleanup.packages.find(&app.family) {
        Err(reason) => Finding::new(id, Kind::Unknown, "Nedá sa zistiť", Some(reason)),
        Ok(None) => Finding::new(id, Kind::AlreadySet, "Nie je v konte", None),
        Ok(Some(_)) => {
            // Keď na nové kontá nečaká, rozhodnú iné kontá a tie odtiaľto nevidno.
            let prepared = cleanup.packages.is_prepared(&app.family);
            let calm = "Jej súbory ostanú v počítači, vrátiť sa bude dať aj bez internetu";
            let note = warning((prepared == Ok(true)).then_some(true));
            let note = note.unwrap_or(calm).to_owned();
            Finding {
                changes: change("v konte", "odobratá"),
                notes: vec![note],
                ..Finding::new(id, Kind::Change, "Je v konte", None)
            }
        }
    }
}

/// Na čo upozorniť, keď nie je isté, že súbory aplikácie v počítači ostanú.
fn warning(stays: Option<bool>) -> Option<&'static str> {
    match stays {
        Some(true) => None,
        Some(false) => {
            Some("Jej súbory už v počítači nie sú, vrátiť ju vie iba Microsoft Store cez internet")
        }
        None => Some(
            "Nie je isté, či jej súbory v počítači ostanú; ak nie, vráti ju iba Microsoft Store cez internet",
        ),
    }
}

/// Odoberie aplikáciu prihlásenému kontu a povie, ako to dopadlo.
pub fn remove(app: &App, cleanup: &Cleanup<'_>, data: &Path) -> Finding {
    let id = &app.id;
    if let Some(problem) = cleanup.problem {
        return Finding::new(id, Kind::Skipped, "Vynechané", Some(problem.to_owned()));
    }
    match zora_core::apps::remove(app, cleanup.packages, &Removed::new(data)) {
        Removal::Removed { stays } => Finding {
            changes: change("v konte", "odobratá"),
            notes: warning(stays).into_iter().map(ToOwned::to_owned).collect(),
            ..Finding::new(id, Kind::Changed, "Odobratá", None)
        },
        Removal::Missing => Finding::new(id, Kind::AlreadySet, "Nie je v konte", None),
        Removal::Running => {
            let reason = "práve beží a ZORA ju násilím nezatvára; zavri ju, chvíľu počkaj a skús to \
                          znova";
            Finding::new(id, Kind::Skipped, "Vynechané", Some(reason.to_owned()))
        }
        Removal::Failed(reason) => Finding::new(id, Kind::Failed, "Nepodarilo sa", Some(reason)),
    }
}

/// Vety do súhrnu, ak beh niečo odobral. Čo sa nezmenilo, to ZORA nesľubuje.
pub fn removed_lines(rows: &[Finding]) -> Vec<String> {
    let removed = rows
        .iter()
        .filter(|row| row.kind == Kind::Changed && row.id.starts_with(PREFIX));
    let removed: Vec<_> = removed.collect();
    if removed.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![format!(
        "Odobraté aplikácie: {}. Vrátiš ich v skupine {GROUP} tlačidlom „Vrátiť aplikácie“.",
        removed.len()
    )];
    if removed.iter().all(|row| row.notes.is_empty()) {
        lines.push(
            "Miesto na disku sa tým neuvoľnilo, ich súbory ostali v počítači, aby sa dali vrátiť."
                .to_owned(),
        );
    }
    lines
}

/// Aplikácie, ktoré ZORA tomuto kontu odobrala, a ich označenia na stránke.
pub fn removed(cleanup: &Cleanup<'_>, data: &Path) -> Result<Vec<(String, Item)>, String> {
    if let Some(problem) = cleanup.problem {
        return Err(problem.to_owned());
    }
    let items = Removed::new(data).items()?.into_iter();
    let pair = |item: Item| {
        let app = cleanup.apps.iter().find(|app| app.family == item.family);
        let id = app.map_or(&item.family, |app| &app.id).clone();
        (id, item)
    };
    Ok(items.map(pair).collect())
}

/// Vráti jednu z nich.
pub fn restore(id: &str, item: &Item, cleanup: &Cleanup<'_>, data: &Path) -> Finding {
    let removed = Removed::new(data);
    let done = zora_core::apps::restore(item, cleanup.apps, cleanup.packages, &removed);
    returned(id, done, false)
}

/// Ako vrátenie dopadlo, alebo keď je `planned`, ako by dopadlo.
fn returned(id: &str, outcome: Return, planned: bool) -> Finding {
    match outcome {
        Return::Returned => Finding {
            changes: change("odobratá", "v konte"),
            ..if planned {
                Finding::new(id, Kind::Change, "Vráti sa", None)
            } else {
                Finding::new(id, Kind::Changed, "Vrátená", None)
            }
        },
        Return::Present => Finding::new(id, Kind::AlreadySet, "Už je v konte", None),
        Return::Gone => {
            let reason = "jej súbory medzitým niekto z počítača odstránil; nájdeš ju v aplikácii \
                          Microsoft Store";
            Finding::new(id, Kind::Skipped, "Nedá sa vrátiť", Some(reason.to_owned()))
        }
        Return::Unknown => {
            let reason = "táto verzia ZORY ju nepozná, vráť ju tou, ktorá ju odobrala";
            Finding::new(id, Kind::Unknown, "Neznáma", Some(reason.to_owned()))
        }
        Return::Failed(reason) if planned => {
            Finding::new(id, Kind::Unknown, "Nedá sa zistiť", Some(reason))
        }
        Return::Failed(reason) => Finding::new(id, Kind::Failed, "Nepodarilo sa", Some(reason)),
    }
}

/// Čo by sa vrátilo. Iba číta.
pub fn plan(cleanup: &Cleanup<'_>, data: &Path) -> Result<UndoPlan, String> {
    let rows: Vec<Finding> = removed(cleanup, data)?
        .into_iter()
        .map(|(id, item)| returned(&id, outlook(&item, cleanup.apps, cleanup.packages), true))
        .collect();
    let some = rows
        .iter()
        .any(|row| matches!(row.kind, Kind::Change | Kind::Unknown));
    let (lines, confirm): (&[&str], _) = if some {
        let lines = &[
            "Vrátia sa aplikácie, ktoré ZORA z tvojho konta odobrala. Internet na to netreba.",
            "Ich pôvodné údaje, napríklad rozohrané hry, sa vrátiť nedajú.",
        ];
        (lines, Some("Vrátiť aplikácie"))
    } else if rows.is_empty() {
        (
            &["ZORA z tvojho konta zatiaľ žiadnu aplikáciu neodobrala."],
            None,
        )
    } else {
        let lines = &["Vrátiť už niet čo. Keď to potvrdíš, ZORA na tieto aplikácie zabudne."];
        (lines, Some("Zabudnúť na ne"))
    };
    Ok(UndoPlan {
        lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        confirm,
        rows,
    })
}

/// Zmienka v návrhu pre tento počítač; nič nezaškrtne. Bez aplikácií v konte ju netreba.
pub fn advice(cleanup: &Cleanup<'_>) -> Option<Advice> {
    let here = |app: &&App| matches!(cleanup.packages.find(&app.family), Ok(Some(_)));
    let names: Vec<&str> = cleanup
        .apps
        .iter()
        .filter(here)
        .map(|app| app.name.as_str())
        .collect();
    (cleanup.problem.is_none() && !names.is_empty()).then(|| Advice {
        what: "Môžeš upratať Windows".to_owned(),
        why: format!(
            "máš v konte aplikácie, ktoré sem dal Microsoft a možno ich nepoužívaš: {}. Vyber si \
             v skupine {GROUP}",
            names.join(", ")
        ),
        page: None,
    })
}
