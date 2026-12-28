//! Jadro ZORY, nezávislé od systému: katalóg nastavení, plán zmien, vykonanie, záznam a vrátenie.
//!
//! Jadro nevolá Windows. Všetko číta a zapisuje cez [`system::System`], takže sa celé dá odskúšať
//! na napodobnenom systéme v pamäti.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod apply;
pub mod apps;
pub mod audit;
pub mod background;
pub mod browsers;
pub mod catalog;
pub mod choice;
pub mod comparison;
pub mod computer;
pub mod describe;
pub mod drive;
pub mod hidden;
pub mod names;
pub mod plan;
pub mod profile;
pub mod programs;
pub mod record;
pub mod release;
pub mod restore_point;
pub mod revert;
pub mod secret;
pub mod signed;
pub mod smb1;
pub mod sounds;
pub mod stamp;
pub mod startup;
pub mod state;
pub mod system;
pub mod templates;

/// Správa o priebehu pre okno alebo textový režim.
#[derive(Debug)]
pub struct Progress<'a, T> {
    /// Poradie od nuly.
    pub index: usize,
    /// Koľko ich je spolu.
    pub total: usize,
    /// Označenie nastavenia.
    pub setting: &'a str,
    /// Výsledok; `None` znamená, že sa práve začína.
    pub result: Option<&'a T>,
}
