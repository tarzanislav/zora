//! Odtlačok stavu na porovnanie pred behom a po ňom. Iba číta a nepotrebuje práva správcu; čo sa zistiť
//! nedá, je `None`.

use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use zora_core::comparison::{Moment, Snapshot};
use zora_core::computer::Computer;

use crate::{computer, facts, service};

/// Táto chvíľa.
pub fn now() -> Moment {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    Moment {
        time: time.map_or(0, |time| time.as_millis() as u64),
        // SAFETY: volanie nemá podmienky.
        uptime: unsafe { GetTickCount64() },
    }
}

/// Dnešný stav. Čo už je v čerstvom prehľade `known`, to sa druhýkrát nezisťuje. Aplikácie konta
/// doplní okno.
pub fn measure(known: Option<&Computer>) -> Snapshot {
    let (disk, startup) = match known {
        Some(known) => (known.disk, known.startup.as_ref().map(Vec::len)),
        None => {
            let (startup, _) = facts::startup();
            (computer::disk(), startup.map(|programs| programs.len()))
        }
    };
    Snapshot {
        at: now(),
        free: disk.map(|(_, free)| free),
        startup: startup.and_then(|count| count.try_into().ok()),
        apps: None,
        services: service::running().ok(),
    }
}

/// To málo, čo sa meria s právami správcu: súbory programov ani nastavenia konta sa s nimi nečítajú.
pub fn free_space(_: Option<&Computer>) -> Snapshot {
    Snapshot {
        at: now(),
        free: computer::disk().map(|(_, free)| free),
        ..Snapshot::default()
    }
}
