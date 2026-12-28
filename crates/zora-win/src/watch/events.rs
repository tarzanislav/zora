//! Denníky udalostí Windows: nové udalosti, ako pribúdajú, a tie, ktoré pribudli, kým Dohľad nebežal.
//! Text udalosti sa od jej zdroja nepýta, čo znamená, vie `zora-watch` podľa čísla.

use std::os::windows::io::AsRawHandle;
use std::ptr;

use windows_sys::Win32::System::EventLog::{EvtSubscribe, EvtSubscribeToFutureEvents};
use zora_core::system::SystemError;

use super::Signal;
use crate::diagnostics::{Event, next, problem, query, render};
use crate::error::{last_code, wide};

/// Koľko udalostí sa vezme naraz.
const BATCH: usize = 16;

/// Nové udalosti z jedného denníka.
#[derive(Debug)]
pub struct Subscription {
    // Zaniká v tomto poradí: najprv odber, až potom značka, ktorú rozsvecuje.
    found: Event,
    signal: Signal,
    /// Naposledy sa všetky nezobrali.
    more: bool,
}

/// Začne odoberať nové udalosti z denníka, ktoré vyhovujú otázke v jazyku XPath.
pub fn subscribe(log: &str, question: &str) -> Result<Subscription, SystemError> {
    let (log, question) = (wide(log)?, wide(question)?);
    let signal = Signal::new()?;
    // SAFETY: texty sú ukončené nulou a volanie prežijú, značka prežije odber. Nulové spojenie je tento
    // počítač; záložka a spätné volanie pri tomto spôsobe odberu majú byť nulové.
    let found = unsafe {
        EvtSubscribe(
            0,
            signal.0.as_raw_handle(),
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
        signal,
        more: false,
    })
}

impl Subscription {
    /// Udalosti, ktoré medzitým pribudli, ako XML, najviac `max`; zvyšok vráti ďalšie volanie. Nečaká.
    /// Udalosť, ktorá je väčšia, než ZORA číta, sa vynechá. Čo sa prečítalo pred chybou, sa nestratí, chybu
    /// povie ďalšie volanie.
    pub fn take(&mut self, max: usize) -> Result<Vec<String>, SystemError> {
        if !self.more && !self.signal.is_on() {
            return Ok(Vec::new());
        }
        // Zhasne sa pred čítaním: čo pribudne počas neho, rozsvieti značku znova.
        self.signal.put_out();
        self.more = true;
        let mut all = Vec::new();
        for _ in 0..max.div_ceil(BATCH) {
            match next(&self.found, BATCH) {
                Ok(events) if events.is_empty() => {
                    self.more = false;
                    break;
                }
                Ok(events) => all.extend(events.iter().filter_map(|event| render(event).ok())),
                Err(_) if !all.is_empty() => break,
                Err(problem) => return Err(problem),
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
