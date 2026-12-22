//! Skrytá časť s právami správcu.
//!
//! Druhou stranou môže byť aj zlomyseľný program bežiaci pod kontom používateľa. Najhoršie, čo
//! smie po potvrdení UAC dosiahnuť, je vykonať voľby počítača z katalógu a vrátiť poslednú zmenu,
//! ktorú zapísala sama skrytá časť.

use std::io::{self, ErrorKind};
use std::time::Duration;

use zora_core::catalog::{Scope, Setting};
use zora_core::record::Record;
use zora_core::system::System;

use crate::protocol::{MAX_REQUEST, Reply, Request, receive, send};
use crate::{Link, Store, part};

/// Okno pošle žiadosť hneď po ohlásení a správy stále číta. Kto mlčí dlhšie, okno nie je.
const PATIENCE: Duration = Duration::from_secs(30);

/// Vykoná jednu žiadosť a skončí. Každá chyba v reči znamená koniec bez odpovede.
///
/// `store` pripraví priečinok na záznamy počítača, a keď mu nemožno veriť, povie prečo.
pub fn serve(
    link: &mut dyn Link,
    system: &mut dyn System,
    catalog: &[Setting],
    store: &dyn Fn() -> Result<Store, String>,
) -> io::Result<()> {
    send(link, PATIENCE, &Reply::Ready)?;
    match receive(link, PATIENCE, MAX_REQUEST)? {
        Request::Set(ids) => {
            let settings = choose(catalog, &ids)?;
            let store = store();
            let target = match &store {
                Ok(store) => store.next(None).map(|number| (store, number)),
                Err(reason) => Err(reason.clone()),
            };
            let mut record = Record::default();
            let mut sink = |reply| send(link, PATIENCE, &reply);
            let computer = Scope::Computer;
            let done = part::set(system, computer, &settings, &target, &mut record, &mut sink);
            if let (true, Ok((store, number))) = (record.entries.is_empty(), &target) {
                // Po neúspešnej zmene mohol ostať prázdny záznam. Neškodí, iba by zavadzal.
                let _ = store.remove(*number);
            }
            done?;
        }
        Request::Undo => {
            if let Err(reason) = undo(link, system, catalog, store) {
                return send(link, PATIENCE, &Reply::Refused(reason));
            }
        }
        Request::Quit => {}
    }
    send(link, PATIENCE, &Reply::Finished)
}

/// Nájde voľby vo vlastnom katalógu. Stačí jedno zlé označenie a nevykoná sa nič.
fn choose<'a>(catalog: &'a [Setting], ids: &[String]) -> io::Result<Vec<&'a Setting>> {
    let mut chosen: Vec<&Setting> = Vec::new();
    for id in ids {
        let setting = catalog
            .iter()
            .find(|setting| setting.id == *id && setting.scope == Scope::Computer)
            .filter(|setting| chosen.iter().all(|other| other.id != setting.id))
            .ok_or(ErrorKind::InvalidData)?;
        chosen.push(setting);
    }
    if chosen.is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(chosen)
}

fn undo(
    link: &mut dyn Link,
    system: &mut dyn System,
    catalog: &[Setting],
    store: &dyn Fn() -> Result<Store, String>,
) -> Result<(), String> {
    let store = store()?;
    let Some(number) = store.newest()? else {
        return Ok(());
    };
    let record = store.load(number)?;
    let settled = part::undo(system, Scope::Computer, catalog, &record, &mut |reply| {
        // Prerušené spojenie sa prejaví pri poslednej správe.
        let _ = send(link, PATIENCE, &reply);
    });
    if settled {
        store.remove(number)?;
    }
    Ok(())
}
