//! Čo o tomto spustení a o pádoch povie Windows. Mimo Windows je tu iba náhrada, aby sa zvyšok dal
//! preložiť a skúšať.

use std::fs::{File, OpenOptions};
use std::path::Path;
use std::time::SystemTime;

use crate::program::Program;

/// Kde a ako program beží.
#[derive(Debug, Clone)]
pub struct Site {
    pub windows: String,
    pub rights: &'static str,
    /// Iba druh miesta, cesta nie.
    pub origin: &'static str,
    pub webview: String,
}

impl Site {
    /// Riadky na začiatok denníka a správy.
    pub fn lines(&self) -> [String; 4] {
        [
            format!("Windows: {}", self.windows),
            format!("Práva: {}", self.rights),
            format!("Program beží z: {}", self.origin),
            format!("WebView2: {}", self.webview),
        ]
    }

    #[cfg(windows)]
    pub fn new(program: &Program) -> Self {
        use zora_helper::windows::Rights;

        let rows = zora_win::computer::windows().rows();
        let windows = rows.into_iter().find(|(name, _)| *name == "Windows");
        let folder = program.window.program_folder();
        Self {
            windows: windows.map(|(_, value)| value).unwrap_or_default(),
            rights: match program.window.rights() {
                Rights::Ordinary => "bežné, prihlásené konto",
                Rights::OtherAccount => "bežné, ale iné konto, než je prihlásené",
                Rights::Elevated => "správca, zvolené „Spustiť ako správca“",
                Rights::AlwaysElevated => "správca stále (UAC je vypnuté alebo vstavaný správca)",
            },
            origin: folder.map_or("neznáme miesto", zora_win::diagnostics::origin),
            // Iba číslo verzie, prehliadač sa tým nespustí.
            webview: tauri::webview_version()
                .unwrap_or_else(|error| format!("nenašiel sa ({error})")),
        }
    }

    #[cfg(not(windows))]
    pub fn new(_: &Program) -> Self {
        Self {
            windows: "nie je".to_owned(),
            rights: "nezistené",
            origin: "neznáme miesto",
            webview: "nezistené".to_owned(),
        }
    }
}

/// Uloží, prečo spadla časť s právami správcu: k jej záznamom do registra, lebo do súborov konta
/// nezapisuje. Bez práv správcu sa nezapíše nič.
#[cfg(windows)]
pub fn save_last_error(text: &str) {
    let _ = zora_win::records::ComputerRecords::default().write_last_error(text);
}

#[cfg(not(windows))]
pub fn save_last_error(_: &str) {}

/// Výsledok posledného behu s právami správcu a posledný pád časti, ktorá ich má.
#[cfg(windows)]
pub fn last_texts() -> [Option<String>; 2] {
    zora_win::records::ComputerRecords::default().last_texts()
}

#[cfg(not(windows))]
pub fn last_texts() -> [Option<String>; 2] {
    [None, None]
}

/// Mená, ktoré sa z textu o páde majú vynechať, keď ešte alebo už nie je kde sa opýtať.
#[cfg(windows)]
pub fn names() -> Vec<(String, &'static str)> {
    let computer = zora_win::names::computer_name().map(|name| (name, "<počítač>"));
    let account = zora_win::process::user_name().map(|name| (name, "<konto>"));
    computer.into_iter().chain(account).collect()
}

#[cfg(not(windows))]
pub fn names() -> Vec<(String, &'static str)> {
    Vec::new()
}

/// Záznamy Windows o páde programu, každý ako XML.
#[cfg(windows)]
pub fn crashes() -> Result<Vec<String>, String> {
    zora_win::diagnostics::crashes().map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub fn crashes() -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

/// Stav rýchleho spustenia.
#[cfg(windows)]
pub fn fast_startup() -> String {
    zora_win::diagnostics::fast_startup()
}

#[cfg(not(windows))]
pub fn fast_startup() -> String {
    "nezistené".to_owned()
}

/// Či sa počítač po tomto čase vypol alebo reštartoval.
#[cfg(windows)]
pub fn restarted_since(time: SystemTime) -> bool {
    zora_win::diagnostics::started().is_some_and(|started| time < started)
}

#[cfg(not(windows))]
pub fn restarted_since(_: SystemTime) -> bool {
    false
}

/// Kým je denník otvorený, iný program ho smie iba čítať.
#[cfg(windows)]
pub fn keep_own(options: &mut OpenOptions) -> &mut OpenOptions {
    zora_win::diagnostics::keep_own(options)
}

#[cfg(not(windows))]
pub fn keep_own(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// Otvorí samotný súbor, nie cieľ odkazu.
#[cfg(windows)]
pub fn open_itself(path: &Path) -> std::io::Result<File> {
    zora_win::diagnostics::open_itself(path)
}

#[cfg(not(windows))]
pub fn open_itself(path: &Path) -> std::io::Result<File> {
    match std::fs::symlink_metadata(path)?.is_symlink() {
        true => Err(std::io::ErrorKind::InvalidInput.into()),
        false => File::open(path),
    }
}

/// Či do súboru práve píše iná ZORA. Mimo Windows sa to nerozozná.
pub fn is_written(path: &Path) -> bool {
    OpenOptions::new().append(true).open(path).is_err()
}

/// Ukáže okienko, ak ho má kto vidieť.
#[cfg(windows)]
pub fn tell(text: &str) {
    if zora_win::screen::has_screen() {
        zora_helper::windows::show_message(text);
    }
}

#[cfg(not(windows))]
pub fn tell(text: &str) {
    eprintln!("ZORA: {text}");
}
