//! Strop proti zaplaveniu: rovnaké riadky v krátkom čase sa spoja do jedného s počtom.

use std::collections::BTreeMap;

/// Ako dlho sa rovnaké riadky počítajú spolu, v milisekundách.
const WINDOW: u64 = 60_000;
/// Koľko rovnakých sa za ten čas zapíše.
const SAME: u32 = 5;
/// Koľko bežných riadkov z jedného zdroja sa za ten čas zapíše spolu a koľko dôležitých. Tie majú vlastný
/// strop, aby ich bežné nevytlačili.
const ALL: u32 = 200;
const ALL_VITAL: u32 = 1000;

#[derive(Debug, Default)]
struct Count {
    since: u64,
    seen: u32,
}

/// Čo sa počíta spolu.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: &'static str,
    vital: bool,
    /// Prázdny text počíta celý zdroj.
    what: String,
}

impl Key {
    fn limit(&self) -> u32 {
        match (self.what.is_empty(), self.vital) {
            (false, _) => SAME,
            (true, false) => ALL,
            (true, true) => ALL_VITAL,
        }
    }
}

/// Počítadlá všetkých zdrojov.
#[derive(Debug, Default)]
pub struct Flood(BTreeMap<Key, Count>);

/// Riadky, ktoré sa vynechali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// Zdroj.
    pub source: &'static str,
    /// Čo sa opakovalo; prázdne znamená rôzne riadky zdroja, ktorých bolo priveľa.
    pub what: String,
    /// Koľkokrát.
    pub times: u32,
}

impl Flood {
    /// Či sa má bežný riadok zapísať. `what` je to, podľa čoho sa opakovanie pozná, bez čísel a časov.
    pub fn allows(&mut self, source: &'static str, what: &str, now: u64) -> bool {
        self.count(source, false, what, now)
    }

    /// Či sa má zapísať dôležitý riadok. Opakovanie je iba ten istý celý text: šiesta iná zlyhaná služba nie
    /// je to isté ako prvá.
    pub fn allows_vital(&mut self, source: &'static str, line: &str, now: u64) -> bool {
        self.count(source, true, line, now)
    }

    fn count(&mut self, source: &'static str, vital: bool, what: &str, now: u64) -> bool {
        let mut fits = |what: &str| {
            let key = Key {
                source,
                vital,
                what: what.to_owned(),
            };
            let limit = key.limit();
            let count = self.0.entry(key).or_insert(Count {
                since: now,
                seen: 0,
            });
            count.seen = count.seen.saturating_add(1);
            count.seen <= limit
        };
        fits(what) && fits("")
    }

    /// Čo sa vynechalo v časoch, ktoré sa už skončili. S `all` aj v tých, ktoré ešte bežia.
    pub fn skipped(&mut self, now: u64, all: bool) -> Vec<Skipped> {
        let mut skipped = Vec::new();
        self.0.retain(|key, count| {
            if !all && now.saturating_sub(count.since) < WINDOW {
                return true;
            }
            if count.seen > key.limit() {
                skipped.push(Skipped {
                    source: key.source,
                    what: key.what.clone(),
                    times: count.seen - key.limit(),
                });
            }
            false
        });
        skipped
    }
}
