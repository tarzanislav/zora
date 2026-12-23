//! Rozdelenie práce medzi okno a skrytú časť s právami správcu.
//!
//! Okno beží s právami prihláseného konta a samo mení iba nastavenia konta. Keď treba zmeniť
//! počítač, spustí cez UAC ten istý súbor ešte raz ako skrytú časť bez okna. Tá od okna prijme iba
//! označenia volieb a nájde si ich vo vlastnom zabudovanom katalógu – nikdy príkaz, cestu ani
//! záznam. Text smie mať iba voľba, ktorá si ho v katalógu pýta, a skrytá časť ho overí znova. Obsah
//! programu na inštaláciu príde v dĺžke zo zabudovaného zoznamu a spustí sa, iba keď má správny
//! odtlačok. Prečo je to takto, opisuje `docs/bezpecnost.md`.
//!
//! - [`Session`] je jediné rozhranie pre okno aj textový režim: voľby rozdelí a výsledky spojí.
//! - [`serve`] je celá práca skrytej časti.
//! - `windows` ich spojí so skutočným Windows; ostatné sa dá skúšať na každom systéme.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod access;
mod helper;
mod part;
pub mod programs;
pub mod protocol;
mod session;
mod store;
pub mod supply;
#[cfg(windows)]
pub mod windows;
mod wire;

pub use helper::{Helper, serve};
pub use session::{Last, Session, Undone};
pub use store::{Folder, Records, begin, run_number};
pub use wire::Wire;

/// Spojenie s druhou časťou programu.
pub trait Link: std::io::Read + std::io::Write {
    /// Odteraz musí všetko čítanie a zápis dokopy skončiť do `time`, inak zlyhá.
    fn limit(&mut self, time: std::time::Duration);
}
