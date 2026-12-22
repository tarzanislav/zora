//! ZORA: okno programu.
//!
//! Okno beží s právami prihláseného konta. Zatiaľ iba zisťuje a ukazuje, nič nenastavuje.
//! Ten istý súbor spustený cez UAC je skrytá časť s právami správcu, pozri `zora-helper`.

// V hotovom programe sa vedľa okna neotvorí čierne okno príkazového riadka.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod view;

use std::process::ExitCode;

use tauri::State;
use zora_core::catalog::{Catalog, embedded};
use zora_core::system::System;

use view::{Finding, Overview};

/// Zoznam volieb, ktorý okno ukáže hneď po otvorení. Počítača sa pritom nedotkne.
#[tauri::command]
fn overview(overview: State<'_, Overview>) -> Overview {
    overview.inner().clone()
}

/// Zistí skutočný stav volieb. Beží mimo vlákna okna, takže okno pri tom nezamrzne.
#[tauri::command(async)]
fn inspect(catalog: State<'_, Catalog>, ids: Vec<String>) -> Result<Vec<Finding>, String> {
    view::inspect(&catalog, &*computer()?, &ids)
}

#[cfg(windows)]
fn computer() -> Result<Box<dyn System>, String> {
    Ok(Box::new(zora_win::ThisComputer))
}

#[cfg(not(windows))]
fn computer() -> Result<Box<dyn System>, String> {
    Err("Stav počítača vie ZORA zistiť iba vo Windows.".to_owned())
}

/// Prvé zo všetkého: skrytá časť sa okna ani jeho knižníc nesmie dotknúť. Keď sa okno otvoriť nemá,
/// vráti kód, s ktorým má program skončiť.
#[cfg(windows)]
fn prepare() -> Result<zora_helper::windows::Window, ExitCode> {
    use zora_helper::windows::{Start, start};

    let refused = match start() {
        Ok(Start::Helper(code)) => return Err(code),
        Ok(Start::Window(window)) => match window.may_show() {
            Ok(()) => return Ok(window),
            Err(reason) => reason,
        },
        Err(reason) => reason,
    };
    show_error(&refused);
    Err(ExitCode::FAILURE)
}

/// Program nemá konzolu, chybu treba ukázať v okienku.
#[cfg(windows)]
fn show_error(text: &str) {
    zora_helper::windows::show_message(text);
}

#[cfg(not(windows))]
fn show_error(text: &str) {
    eprintln!("ZORA: {text}");
}

fn main() -> ExitCode {
    // Hodnota žije do konca programu, dovtedy sa jeho súbor nedá vymeniť.
    #[cfg(windows)]
    let window = match prepare() {
        Ok(window) => window,
        Err(code) => return code,
    };
    #[cfg(windows)]
    let access = window.folder_access();
    #[cfg(not(windows))]
    let access = zora_helper::access::FolderAccess::ThisAccount;

    let catalog = match embedded() {
        Ok(catalog) => catalog,
        Err(_) => {
            show_error("Zabudovaný katalóg volieb je chybný. Stiahni si ZORU znova.");
            return ExitCode::FAILURE;
        }
    };
    let result = tauri::Builder::default()
        .manage(view::overview(&catalog, &access))
        .manage(catalog)
        .invoke_handler(tauri::generate_handler![overview, inspect])
        .run(tauri::generate_context!());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error(&format!("Okno sa nepodarilo otvoriť: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    const CONFIG: &str = include_str!("../tauri.conf.json");
    const CAPABILITY: &str = include_str!("../capabilities/main.json");
    const BUILD: &str = include_str!("../build.rs");
    const PAGE: &str = include_str!("../ui/index.html");
    const SCRIPT: &str = include_str!("../ui/main.js");

    #[test]
    fn version_has_a_single_source() {
        // verzia v nastavení okna by sa mohla rozísť s Cargo.toml
        assert!(!CONFIG.contains("\"version\""));
    }

    #[test]
    fn window_stays_locked_down() {
        assert!(CONFIG.contains(r#""default-src": "'none'""#));
        assert!(!CONFIG.contains("unsafe-"));
        assert!(!CONFIG.contains("dangerous"));
        assert!(CONFIG.contains(r#""freezePrototype": true"#));
    }

    /// Kým okno nemá čím meniť, nesmie sa sem taký príkaz dostať omylom.
    #[test]
    fn window_can_only_look() {
        assert!(CAPABILITY.contains(r#""permissions": ["allow-overview", "allow-inspect"]"#));
        assert!(BUILD.contains(r#"&["overview", "inspect"]"#));
        for source in [include_str!("main.rs"), include_str!("view.rs")] {
            let code = source.split("#[cfg(test)]").next().unwrap();
            assert!(!code.contains("session") && !code.contains(".write("));
        }
    }

    #[test]
    fn page_has_no_inline_code_or_remote_content() {
        assert!(!PAGE.contains("<style") && !PAGE.contains("style="));
        assert!(!PAGE.contains(" on") && !PAGE.contains("http"));
        assert_eq!(PAGE.matches("<script").count(), 1);
        assert!(PAGE.contains(r#"<script src="main.js" defer></script>"#));
        // údaje sa do stránky vkladajú iba ako text
        for danger in ["HTML", "eval", "http", "setTimeout", "setInterval"] {
            assert!(!SCRIPT.contains(danger), "{danger}");
        }
    }
}
