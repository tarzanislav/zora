//! Skrytá časť s právami správcu.
//!
//! Druhou stranou môže byť aj zlomyseľný program bežiaci pod kontom používateľa. Najhoršie, čo
//! smie po potvrdení UAC dosiahnuť, je vykonať voľby počítača z katalógu, vypnúť nechránený program po
//! štarte, ktorý tu naozaj je, pomenovať počítač a jeho pracovnú skupinu podľa pravidiel, vrátiť
//! poslednú zmenu, ktorú zapísala sama skrytá časť, a zmazať záznam o tom, čo sa pritom vrátiť
//! nepodarilo. O programoch rozhodne až človek v okienku, ktoré ukáže skrytá časť sama, pozri
//! [`crate::programs`].

use std::io::{self, ErrorKind};
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::choice::{Choice, choose};
use zora_core::plan::{Status, plan};
use zora_core::programs::{Programs, separate};
use zora_core::system::System;

use crate::part::{self, Run, needless};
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
    pub programs: &'a Programs,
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
            let separated = separate(&programs.programs, choices);
            let (wanted, choices) = separated.map_err(|_| ErrorKind::InvalidData)?;
            if wanted.is_empty() || !choices.is_empty() {
                let settings = permitted(system, catalog, &choices)?;
                let all = settings.iter();
                let (points, others): (Vec<_>, Vec<_>) = all.partition(|s| s.is_restore_point());
                let mut run = Run::new(records);
                let mut sink = |reply| send(link, PATIENCE, &reply);
                if let Ok(number) = run.number() {
                    sink(Reply::Record(number))?;
                }
                // Bod má zachytiť počítač, ktorého sa ešte nikto nedotkol, preto je prvý.
                if wanted.is_empty() && !will_change(system, &others) {
                    points.iter().try_for_each(|point| sink(needless(point)))?;
                } else {
                    run.set(system, Scope::Computer, &points, &mut sink)?;
                }
                run.set(system, Scope::Computer, &others, &mut sink)?;
            }
            install(link, PATIENCE, workshop, programs.number, &wanted)?;
        }
        Request::Undo { record, close } => {
            if let Err(reason) = undo(link, system, catalog, records, record, close) {
                return send(link, PATIENCE, &Reply::Refused(reason));
            }
        }
        Request::Uninstall(ids) => uninstall(link, PATIENCE, workshop, &ids)?,
    }
    send(link, PATIENCE, &Reply::Finished)
}

/// Či je z týchto volieb aspoň jednu treba naozaj nastaviť.
fn will_change(system: &dyn System, settings: &[&Setting]) -> bool {
    let items = plan(system, settings.iter().copied());
    (items.iter()).any(|item| matches!(item.status, Status::Change(_)))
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
