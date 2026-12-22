//! Skrytá časť s právami správcu.
//!
//! Druhou stranou môže byť aj zlomyseľný program bežiaci pod kontom používateľa. Najhoršie, čo
//! smie po potvrdení UAC dosiahnuť, je vykonať voľby počítača z katalógu, pomenovať počítač a jeho
//! pracovnú skupinu podľa pravidiel a vrátiť poslednú zmenu, ktorú zapísala sama skrytá časť.

use std::io::{self, ErrorKind};
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::choice::{Choice, choose};
use zora_core::record::Record;
use zora_core::system::System;

use crate::part::{self, Target};
use crate::protocol::{MAX_REQUEST, Reply, Request, receive, send};
use crate::store::newest;
use crate::{Link, Records, begin};

/// Okno pošle žiadosť hneď po ohlásení a správy stále číta. Kto mlčí dlhšie, okno nie je.
const PATIENCE: Duration = Duration::from_secs(30);

/// Vykoná jednu žiadosť a skončí. Každá chyba v reči znamená koniec bez odpovede.
pub fn serve(
    link: &mut dyn Link,
    system: &mut dyn System,
    catalog: &[Setting],
    records: &dyn Records,
) -> io::Result<()> {
    send(link, PATIENCE, &Reply::Ready)?;
    match receive(link, PATIENCE, MAX_REQUEST)? {
        Request::Set(choices) => {
            let settings = permitted(system, catalog, &choices)?;
            let settings: Vec<&Setting> = settings.iter().collect();
            let target: Target<'_> = begin(records, None).map(|number| (records, number));
            let mut record = Record::default();
            let mut sink = |reply| send(link, PATIENCE, &reply);
            let computer = Scope::Computer;
            let done = part::set(system, computer, &settings, &target, &mut record, &mut sink);
            if let (true, Ok((_, number))) = (record.entries.is_empty(), &target) {
                // Nič sa nezmenilo. Prázdny beh neškodí, pri vrátení by iba zavadzal.
                let _ = records.remove(*number);
            }
            done?;
        }
        Request::Undo => {
            if let Err(reason) = undo(link, system, catalog, records) {
                return send(link, PATIENCE, &Reply::Refused(reason));
            }
        }
    }
    send(link, PATIENCE, &Reply::Finished)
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

fn undo(
    link: &mut dyn Link,
    system: &mut dyn System,
    catalog: &[Setting],
    records: &dyn Records,
) -> Result<(), String> {
    let Some(number) = newest(records)? else {
        return Ok(());
    };
    let record = records.load(number)?;
    let settled = part::undo(system, Scope::Computer, catalog, &record, &mut |reply| {
        // Prerušené spojenie sa prejaví pri poslednej správe.
        let _ = send(link, PATIENCE, &reply);
    });
    if settled {
        records.remove(number)?;
    }
    Ok(())
}
