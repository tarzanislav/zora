//! Návrh pre tento počítač a jeho prehľad pre okno. Pravidlá sú v [`zora_core::audit`].

use serde::Serialize;
use zora_core::audit::{Audit, audit};
use zora_core::catalog::Setting;
use zora_core::computer::{Computer, UNKNOWN};
use zora_core::plan::plan;
use zora_core::system::System;
use zora_core::templates::embedded;

use crate::apps::{Cleanup, advice};

/// Všetko, čo okno o počítači ukáže.
#[derive(Debug, Serialize)]
pub struct Suggestion {
    #[serde(flatten)]
    audit: Audit,
    /// Prehľad po riadkoch: názov a hodnota.
    rows: Vec<(&'static str, String)>,
}

impl Suggestion {
    /// Čo sa o počítači zistiť nedalo.
    pub fn unknown(&self) -> Vec<&'static str> {
        let unknown = self
            .rows
            .iter()
            .filter(|(_, value)| value.contains(UNKNOWN));
        unknown.map(|(name, _)| *name).collect()
    }
}

/// Zostaví návrh z faktov a z dnešného stavu všetkých volieb. Iba číta.
pub fn suggest(
    computer: &Computer,
    catalog: &[Setting],
    system: &dyn System,
    cleanup: &Cleanup<'_>,
) -> Result<Suggestion, String> {
    let templates = embedded(catalog).map_err(|_| "Zabudované šablóny sú chybné.")?;
    let mut audit = audit(computer, &plan(system, catalog), &templates);
    audit.advice.extend(advice(cleanup));
    Ok(Suggestion {
        audit,
        rows: computer.rows(),
    })
}
