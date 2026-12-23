//! Skrytá časť s právami správcu.
//!
//! Druhou stranou môže byť aj zlomyseľný program bežiaci pod kontom používateľa. Najhoršie, čo
//! smie po potvrdení UAC dosiahnuť, je vykonať voľby počítača z katalógu, pomenovať počítač a jeho
//! pracovnú skupinu podľa pravidiel, vrátiť poslednú zmenu, ktorú zapísala sama skrytá časť, a zmazať
//! záznam o tom, čo sa pritom vrátiť nepodarilo. O programoch rozhodne až človek v okienku, ktoré
//! ukáže skrytá časť sama, pozri [`crate::programs`].

use std::io::{self, ErrorKind};
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::choice::{Choice, choose};
use zora_core::programs::{PREFIX, Program};
use zora_core::system::System;

use crate::part::{self, Run};
use crate::programs::{Workshop, install, uninstall};
use crate::protocol::{MAX_REQUEST, Reply, Request, receive, send};
use crate::store::newest;
use crate::{Link, Records};

/// Okno pošle žiadosť hneď po ohlásení a správy stále číta. Kto mlčí dlhšie, okno nie je.
const PATIENCE: Duration = Duration::from_secs(30);

/// S čím skrytá časť pracuje. Nič z toho neurčuje druhá strana.
pub struct Helper<'a> {
    /// Tento počítač.
    pub system: &'a mut dyn System,
    /// Zabudovaný katalóg volieb.
    pub catalog: &'a [Setting],
    /// Záznamy počítača.
    pub records: &'a dyn Records,
    /// Zabudovaný zoznam programov.
    pub programs: &'a [Program],
    /// Inštalovanie programov.
    pub workshop: &'a mut dyn Workshop,
}

/// Vykoná jednu žiadosť a skončí. Každá chyba v reči znamená koniec bez odpovede.
pub fn serve(link: &mut dyn Link, helper: Helper<'_>) -> io::Result<()> {
    let Helper {
        system,
        catalog,
        records,
        programs,
        workshop,
    } = helper;
    send(link, PATIENCE, &Reply::Ready)?;
    match receive(link, PATIENCE, MAX_REQUEST)? {
        Request::Set(choices) => {
            let (wanted, choices): (Vec<Choice>, Vec<Choice>) =
                (choices.into_iter()).partition(|choice| choice.id.starts_with(PREFIX));
            let wanted = known(programs, &wanted)?;
            if wanted.is_empty() || !choices.is_empty() {
                let settings = permitted(system, catalog, &choices)?;
                let settings: Vec<&Setting> = settings.iter().collect();
                let mut run = Run::new(records);
                let mut sink = |reply| send(link, PATIENCE, &reply);
                if let Ok(number) = run.number() {
                    sink(Reply::Record(number))?;
                }
                run.set(system, Scope::Computer, &settings, &mut sink)?;
            }
            install(link, PATIENCE, workshop, &wanted)?;
        }
        Request::Undo { record, close } => {
            if let Err(reason) = undo(link, system, catalog, records, record, close) {
                return send(link, PATIENCE, &Reply::Refused(reason));
            }
        }
        Request::Uninstall(ids) => uninstall(link, PATIENCE, workshop, programs, &ids)?,
    }
    send(link, PATIENCE, &Reply::Finished)
}

/// Nájde programy vo vlastnom zozname. Neznámy, opakovaný alebo s textom odmietne celú žiadosť.
fn known<'a>(programs: &'a [Program], choices: &[Choice]) -> io::Result<Vec<&'a Program>> {
    let mut found: Vec<&Program> = Vec::new();
    for Choice { id, text } in choices {
        let program = programs.iter().find(|program| program.id == *id);
        let program = program.filter(|_| text.is_none() && found.iter().all(|p| p.id != *id));
        found.push(program.ok_or(ErrorKind::InvalidData)?);
    }
    Ok(found)
}

/// Nájde voľby vo vlastnom katalógu a texty overí sama, nech okno tvrdí čokoľvek. Stačí jedna
/// chyba a nevykoná sa nič.
fn permitted(
    system: &dyn System,
    catalog: &[Setting],
    choices: &[Choice],
) -> io::Result<Vec<Setting>> {
    let settings = choose(system, catalog, choices).map_err(|_| ErrorKind::InvalidData)?;
    let own = |setting: &Setting| setting.scope == Scope::Computer;
    if settings.is_empty() || !settings.iter().all(own) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(settings)
}

/// Vráti posledný beh zo svojich záznamov. Číslu od okna sa neverí: keď to nie je číslo posledného
/// behu, nevráti sa nič.
fn undo(
    link: &mut dyn Link,
    system: &mut dyn System,
    catalog: &[Setting],
    records: &dyn Records,
    expected: u64,
    close: bool,
) -> Result<(), String> {
    let run = newest(records)?.filter(|(number, _)| *number == expected);
    let run = run.ok_or("zmeny počítača sú medzitým iné; pozri si ich a skús to znova")?;
    let mut sink = |reply| {
        // Prerušené spojenie sa prejaví pri poslednej správe.
        let _ = send(link, PATIENCE, &reply);
    };
    part::undo(
        system,
        Scope::Computer,
        catalog,
        records,
        &run,
        close,
        &mut sink,
    )
}
