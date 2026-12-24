//! Programy po štarte pre okno: zvlášť položky konta a počítača, pri každej rada a kto program vydal.
//!
//! Čo s programom, rozhodujú pravidlá v [`zora_core::startup`]; tu sa iba zoradia a opíšu.

use serde::Serialize;
use zora_core::catalog::Scope;
use zora_core::startup::{Found, Program, Verdict};

use crate::view::{GroupView, Kind, setting_view};

/// Všetko, čo okno o programoch po štarte ukáže.
#[derive(Debug, Serialize)]
pub struct StartupView {
    groups: Vec<GroupView>,
    /// Čo znamená zaškrtnutie.
    hint: &'static str,
    /// Čo v zozname nie je.
    notes: Vec<String>,
}

/// Zostaví skupiny. Prázdna sa vynechá.
pub fn view(found: &Found) -> StartupView {
    let group = |(scope, name): (Scope, &str)| {
        let own = found.programs.iter();
        let mut own: Vec<&Program> = own.filter(|p| p.item.source().scope() == scope).collect();
        // Najprv to, o čom sa má rozhodnúť; vypnuté a chránené na konci.
        own.sort_by_cached_key(|program| {
            let order = match program.verdict().0 {
                _ if !program.on => 4,
                Verdict::Disable => 0,
                Verdict::Undecided => 1,
                Verdict::Keep => 2,
                Verdict::Guarded => 3,
            };
            (order, program.name().to_lowercase())
        });
        (!own.is_empty()).then(|| GroupView {
            name: name.to_owned(),
            settings: own.into_iter().map(item).collect(),
            ..GroupView::default()
        })
    };
    let groups = [
        (Scope::Account, "Po štarte: konto"),
        (Scope::Computer, "Po štarte: počítač"),
    ];
    let mut notes = vec!["Aplikácie zo Store vypneš iba v Nastaveniach.".to_owned()];
    if found.strange > 0 {
        notes.push(format!(
            "Vynechané položky s neobvyklým názvom: {}. Pozri si ich v Správcovi úloh.",
            found.strange
        ));
    }
    StartupView {
        groups: groups.into_iter().filter_map(group).collect(),
        hint: "Zaškrtnuté sa už samo nespustí.",
        notes,
    }
}

fn item(program: &Program) -> crate::view::SettingView {
    let mut view = setting_view(&program.setting());
    let (verdict, _) = program.verdict();
    view.suggested = Some(verdict == Verdict::Disable);
    view.labels = match verdict {
        Verdict::Guarded => vec![(Kind::NotApplicable, "Ostáva")],
        Verdict::Keep => vec![(Kind::Change, "Ponechať")],
        Verdict::Disable => vec![(Kind::Change, "Navrhujem vypnúť")],
        Verdict::Undecided => vec![(Kind::Change, "Rozhodni sám")],
    };
    view.labels.push((Kind::AlreadySet, "Vypnuté"));
    let maker = program.maker.as_ref();
    let maker = maker.map_or("neuvedený".to_owned(), |maker| {
        format!("{maker} (tvrdí to súbor)")
    });
    view.facts.push(("Vydavateľ", maker));
    let file = program.file();
    if !file.is_empty() {
        view.facts.push(("Súbor", file));
    }
    view
}
