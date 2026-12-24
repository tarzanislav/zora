//! Starý sieťový protokol SMB 1. Vo Windows je to voliteľná súčasť zložená zo štyroch.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Jedna časť súčasti.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    /// Hlavná; bez nej nefunguje ani jedna z ostatných.
    Protocol,
    /// Prístup z tohto počítača k iným zariadeniam.
    Client,
    /// Prístup iných zariadení k priečinkom a tlačiarňam tohto počítača.
    Server,
    /// Po pätnástich dňoch bez použitia Windows protokol odoberie sám.
    AutomaticRemoval,
}

impl Part {
    /// Všetky časti, hlavná prvá.
    pub const ALL: [Self; 4] = [
        Self::Protocol,
        Self::Client,
        Self::Server,
        Self::AutomaticRemoval,
    ];

    /// Ako ju volá Windows.
    pub fn name(self) -> &'static str {
        match self {
            Self::Protocol => "SMB1Protocol",
            Self::Client => "SMB1Protocol-Client",
            Self::Server => "SMB1Protocol-Server",
            Self::AutomaticRemoval => "SMB1Protocol-Deprecation",
        }
    }
}

/// Zapnuté časti; žiadna znamená, že je protokol vypnutý.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Smb1(pub BTreeSet<Part>);

impl Smb1 {
    /// Stav slovami.
    pub(crate) fn describe(&self) -> String {
        let has = |part| self.0.contains(&part);
        match (has(Part::Client), has(Part::Server)) {
            _ if self.0.is_empty() => "vypnutý",
            (true, true) => "zapnutý v oboch smeroch",
            (true, false) => "zapnutý na prístup k iným zariadeniam",
            (false, true) => "zapnutý na prístup k tomuto počítaču",
            (false, false) => "zapnutý, ale bez použitia",
        }
        .to_owned()
    }
}
