//! Dohľad: čo sa v počítači deje, kým beží ZORA. Samostatný proces bez okna a bez práv správcu, ktorý iba
//! číta a píše do vlastného súboru. So skrytou časťou nehovorí a nič od nej nedostane.
//!
//! Z troch zdrojov skladá jeden súbor: denníky udalostí Windows ([`events`]), snímky stavu a ich rozdiel
//! ([`snapshot`], [`compare`]) a procesy ([`processes`]). Kto zmenu urobil, sa bez práv správcu zistiť
//! nedá, iba odvodiť z miesta, času a záznamu ZORY na vrátenie.
//!
//! Windows zastupuje [`World`], takže sa to dá skúšať na každom systéme. O okne nevie nič, spúšťa ho
//! `app`. Súbory a priečinok `logy` má spoločné s denníkom ([`files`]).

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod compare;
pub mod events;
pub mod files;
pub mod flood;
pub mod memory;
pub mod output;
pub mod processes;
pub mod snapshot;
pub mod text;
mod watch;
#[cfg(windows)]
pub mod windows;

pub use watch::{Load, Opened, Subject, Usage, Watch, World};
