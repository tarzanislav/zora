//! Programy v okne: ako ich ukáže, ako dopadli a čo by sa odinštalovalo. Počítač sa tu iba číta.

use serde::Serialize;
use zora_core::programs::{Age, Presence, Program};
use zora_helper::programs::{Place, only_files, resolve};
use zora_helper::protocol::{ProgramReport, ProgramResult};
use zora_helper::supply::{BESIDE, Shop};

use crate::run::UndoPlan;
use crate::view::{ChangeView, Finding, GroupView, Kind, SettingView};

/// Čo povedať, keď sa o programoch rozhodne ešte raz mimo okna.
const ASKS: &str = "Windows sa pri tom opýta na povolenie. Zoznam programov potom ukáže ešte malé \
                    okienko ZORY, ten potvrď tiež.";

const GONE: &str = "medzitým ho odinštaloval niekto iný";

/// Podľa čoho okno programy rozdelí a z čoho spočíta, koľko sa stiahne.
#[derive(Debug, Clone, Serialize)]
pub struct ProgramView {
    section: String,
    size: u64,
}

/// Skupina programov v zozname volieb; bez programov nie je.
pub fn group(programs: &[Program]) -> Option<GroupView> {
    (!programs.is_empty()).then(|| GroupView {
        name: "Programy".to_owned(),
        settings: programs.iter().map(view).collect(),
        programs: true,
        ..GroupView::default()
    })
}

fn view(program: &Program) -> SettingView {
    SettingView {
        id: program.id.clone(),
        name: program.name.clone(),
        description: program.description.clone(),
        side_effect: program.side_effect.clone(),
        facts: vec![
            // Najdlhší údaj je prvý, má vo všetkých vzhľadoch najviac miesta.
            ("Licencia", program.license.clone()),
            ("Vydavateľ", program.publisher.clone()),
            ("Stiahne sa", program.megabytes()),
            ("Na disku", format!("asi {} MB", program.disk)),
        ],
        technical: technical(program),
        computer: true,
        program: Some(ProgramView {
            section: program.section.clone(),
            size: program.size,
        }),
        ..SettingView::default()
    }
}

fn technical(program: &Program) -> Vec<String> {
    let mut lines = vec![program.website.clone(), program.url.clone()];
    lines.extend(
        program
            .sha256
            .as_ref()
            .map(|hash| format!("SHA-256 {hash}")),
    );
    if let Some(latest) = &program.latest {
        lines.push(format!(
            "podpis {}, kľúč certifikačnej autority SHA-256 {}",
            program.signer.as_deref().unwrap_or_default(),
            latest.authority
        ));
        lines.push(format!("najnižšia prijatá verzia {}", program.version));
    } else {
        lines.push(format!("parametre {}", program.parameters));
    }
    let name = program.file_name();
    lines.push(format!("názov súboru v priečinku {BESIDE}: {name}"));
    lines
}

/// Jedna zmena programu: z čoho na čo.
fn change(from: &str, to: &str) -> Vec<ChangeView> {
    vec![ChangeView {
        name: "program".to_owned(),
        from: from.to_owned(),
        to: to.to_owned(),
        private: None,
    }]
}

/// Skutočný stav programu a čo by sa s ním stalo.
pub fn preview(program: &Program, shop: &Shop<'_>) -> Finding {
    let Some(report) = shop.judge(program) else {
        let size = program.megabytes();
        let mut notes = vec![format!(
            "Stiahne sa {size}, ak súbor nie je v priečinku {BESIDE}"
        )];
        if program.latest.is_some() {
            notes.push(format!(
                "Súbor ZORA vopred nevyskúšala. Overí, že ho podpísal {} a že je to naozaj {}; potom sa \
                 aktualizuje sám",
                program.signer.as_deref().unwrap_or_default(),
                program.name
            ));
        }
        let age = program.age(shop.today);
        if matches!(age, Age::Aging(_)) {
            notes.push(format!("Pozor, {age}"));
        }
        return Finding {
            changes: change(
                "nie je",
                program.exact_version().unwrap_or("najnovšia verzia"),
            ),
            notes,
            ..Finding::new(&program.id, Kind::Change, "Nie je v počítači", None)
        };
    };
    let id = program.id.clone();
    match report {
        ProgramReport::Skipped(why) => {
            Finding::new(&id, Kind::NotApplicable, "Neinštaluje sa", Some(why))
        }
        ProgramReport::Failed(why) => Finding::new(&id, Kind::Unknown, "Nedá sa zistiť", Some(why)),
        report => {
            let program = id;
            finding(&ProgramResult { program, report }, shop.programs)
        }
    }
}

/// Ako program dopadol. Odinštalovaný už v zozname byť nemusí.
pub fn finding(result: &ProgramResult, programs: &[Program]) -> Finding {
    let id = &result.program;
    let program = programs.iter().find(|program| program.id == *id);
    match &result.report {
        ProgramReport::Installed { version, restart } => Finding {
            changes: change("nebol", version),
            restart: *restart,
            ..Finding::new(id, Kind::Changed, "Nainštalovaný", None)
        },
        ProgramReport::Present(version) => {
            let version = version.as_deref();
            let (kind, label) = match program.map(|program| program.compare(version)) {
                Some(Presence::Older) => (Kind::Older, "Staršia verzia"),
                Some(Presence::Newer) => (Kind::AlreadySet, "Novšia verzia"),
                _ => (Kind::AlreadySet, "Už v počítači"),
            };
            let reason = program.map(|program| program.describe_present(version));
            Finding::new(id, kind, label, reason)
        }
        ProgramReport::Removed { restart } => Finding {
            changes: change("bol", "odinštalovaný"),
            restart: *restart,
            ..Finding::new(id, Kind::Changed, "Odinštalovaný", None)
        },
        ProgramReport::Gone => {
            let reason = Some(GONE.to_owned());
            Finding::new(id, Kind::AlreadySet, "Už tam nie je", reason)
        }
        ProgramReport::Failed(why) => {
            Finding::new(id, Kind::Failed, "Nepodarilo sa", Some(why.clone()))
        }
        ProgramReport::Skipped(why) => {
            Finding::new(id, Kind::Skipped, "Vynechané", Some(why.clone()))
        }
    }
}

/// Čo by sa odinštalovalo: všetko, čo pridala ZORA. Iba číta.
pub fn removal(shop: &Shop<'_>) -> Result<UndoPlan, String> {
    let mut rows = Vec::new();
    for (id, added) in shop.inventory.added()? {
        rows.push(match resolve(shop.inventory, &added)? {
            Place::Listed(found) => {
                let version = found.version.unwrap_or(added.version);
                Finding {
                    changes: change(&format!("{} {version}", added.name), "nebude"),
                    ..Finding::new(&id, Kind::Change, "Odinštaluje sa", None)
                }
            }
            Place::Files => {
                let reason = format!("{}: {}", added.name, only_files(&added));
                Finding::new(&id, Kind::Unknown, "Ostali súbory", Some(reason))
            }
            Place::Gone => {
                let reason = format!("{}: {GONE}", added.name);
                Finding::new(&id, Kind::AlreadySet, "Už tam nie je", Some(reason))
            }
        });
    }
    let lines = if rows.is_empty() {
        vec!["ZORA zatiaľ žiadny program nepridala.".to_owned()]
    } else {
        vec![
            "Odinštalujú sa iba programy, ktoré pridala ZORA. Tvoje súbory a nastavenia programov \
             ostanú."
                .to_owned(),
            "Najprv programy zavri, ZORA ich sama nezatvára.".to_owned(),
            ASKS.to_owned(),
        ]
    };
    let useful = rows.iter().any(|row| row.kind != Kind::Unknown);
    let confirm = useful.then_some("Odinštalovať programy");
    Ok(UndoPlan {
        lines,
        rows,
        confirm,
    })
}
