//! Strop proti zaplaveniu: rovnaké riadky v krátkom čase sa spoja do jedného s počtom.

use std::collections::BTreeMap;

/// Ako dlho sa rovnaké riadky počítajú spolu, v milisekundách.
const WINDOW: u64 = 60_000;
/// Koľko rovnakých sa za ten čas zapíše.
const SAME: u32 = 5;
/// Koľko riadkov z jedného zdroja sa za ten čas zapíše spolu.
const ALL: u32 = 200;

#[derive(Debug, Default)]
struct Count {
    since: u64,
    seen: u32,
}

/// Počítadlá všetkých zdrojov.
#[derive(Debug, Default)]
pub struct Flood {
    /// Podľa zdroja a riadka; prázdny riadok počíta celý zdroj.
    counts: BTreeMap<(&'static str, String), Count>,
}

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
    /// Či sa má riadok zapísať. `what` je to, podľa čoho sa opakovanie pozná, bez čísel a časov.
    pub fn allows(&mut self, source: &'static str, what: &str, now: u64) -> bool {
        let mut count = |what: &str, limit: u32| {
            let count = self
                .counts
                .entry((source, what.to_owned()))
                .or_insert(Count {
                    since: now,
                    seen: 0,
                });
            count.seen = count.seen.saturating_add(1);
            count.seen <= limit
        };
        count(what, SAME) && count("", ALL)
    }

    /// Čo sa vynechalo v časoch, ktoré sa už skončili. S `all` aj v tých, ktoré ešte bežia.
    pub fn skipped(&mut self, now: u64, all: bool) -> Vec<Skipped> {
        let mut skipped = Vec::new();
        self.counts.retain(|(source, what), count| {
            if !all && now.saturating_sub(count.since) < WINDOW {
                return true;
            }
            let limit = if what.is_empty() { ALL } else { SAME };
            if count.seen > limit {
                skipped.push(Skipped {
                    source,
                    what: what.clone(),
                    times: count.seen - limit,
                });
            }
            false
        });
        skipped
    }
}
