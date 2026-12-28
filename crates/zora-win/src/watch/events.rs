//! Denníky udalostí Windows: nové udalosti, ako pribúdajú, a tie, ktoré pribudli, kým Dohľad nebežal.
//! Text udalosti sa od jej zdroja nepýta, čo znamená, vie `zora-watch` podľa čísla.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_INVALID_OPERATION, ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT};
use windows_sys::Win32::System::EventLog::{EvtSubscribe, EvtSubscribeToFutureEvents};
use windows_sys::Win32::System::Threading::CreateEventW;
use zora_core::system::SystemError;

use crate::diagnostics::{Event, fetch, next, problem, query, render};
use crate::error::{error, last_code, wide};

/// Koľko udalostí sa vezme naraz.
const BATCH: usize = 16;

/// Nové udalosti z jedného denníka.
#[derive(Debug)]
pub struct Subscription {
    // Zaniká v tomto poradí: najprv odber, až potom značka, ktorou Windows ohlasuje nové udalosti. Bez nej
    // odber nevznikne, Dohľad sa však pýta sám v každom kole.
    found: Event,
    _signal: OwnedHandle,
}

/// Začne odoberať nové udalosti z denníka, ktoré vyhovujú otázke v jazyku XPath.
pub fn subscribe(log: &str, question: &str) -> Result<Subscription, SystemError> {
    let (log, question) = (wide(log)?, wide(question)?);
    // SAFETY: nulové ukazovatele znamenajú bežné zabezpečenie a značku bez názvu, inému programu teda
    // neprístupnú.
    let signal = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if signal.is_null() {
        return Err(error(last_code()));
    }
    // SAFETY: značka je práve vytvorená, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let signal = unsafe { OwnedHandle::from_raw_handle(signal) };
    // SAFETY: texty sú ukončené nulou a volanie prežijú, značka prežije odber. Nulové spojenie je tento
    // počítač; záložka a spätné volanie pri tomto spôsobe odberu majú byť nulové.
    let found = unsafe {
        EvtSubscribe(
            0,
            signal.as_raw_handle(),
            log.as_ptr(),
            question.as_ptr(),
            0,
            ptr::null(),
            None,
            EvtSubscribeToFutureEvents,
        )
    };
    if found == 0 {
        return Err(problem(last_code()));
    }
    Ok(Subscription {
        found: Event(found),
        _signal: signal,
    })
}

impl Subscription {
    /// Udalosti, ktoré medzitým pribudli, ako XML, najviac `max`; zvyšok vráti ďalšie volanie. Nečaká.
    /// Udalosť, ktorá je väčšia, než ZORA číta, sa vynechá. Čo sa prečítalo pred chybou, sa nestratí, chybu
    /// povie ďalšie volanie.
    pub fn take(&mut self, max: usize) -> Result<Vec<String>, SystemError> {
        let mut all = Vec::new();
        while all.len() < max {
            match fetch(&self.found, BATCH.min(max - all.len()), 0) {
                Ok(events) if events.is_empty() => break,
                Ok(events) => all.extend(events.iter().filter_map(|event| render(event).ok())),
                // Všetko tri znamená, že nič nové nie je; ktoré z nich Windows povie, sa mení.
                Err(ERROR_NO_MORE_ITEMS | ERROR_INVALID_OPERATION | ERROR_TIMEOUT) => break,
                Err(_) if !all.is_empty() => break,
                Err(code) => return Err(error(code)),
            }
        }
        Ok(all)
    }
}

/// Udalosti, ktoré už v denníku sú, od najnovšej, ako XML. Skončí sa pri prvej, ktorú `wanted` nechce,
/// a najneskôr po `max`.
pub fn history(
    log: &str,
    question: &str,
    max: usize,
    wanted: impl Fn(&str) -> bool,
) -> Result<Vec<String>, SystemError> {
    let (log, question) = (wide(log)?, wide(question)?);
    // SAFETY: oba texty sú ukončené nulou a volanie prežijú.
    let results = unsafe { query(log.as_ptr(), question.as_ptr()) }?;
    let mut all = Vec::new();
    while all.len() < max {
        let events = next(&results, BATCH)?;
        if events.is_empty() {
            break;
        }
        for xml in events.iter().filter_map(|event| render(event).ok()) {
            if !wanted(&xml) || all.len() == max {
                return Ok(all);
            }
            all.push(xml);
        }
    }
    Ok(all)
}
