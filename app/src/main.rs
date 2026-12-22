//! ZORA: okno programu.
//!
//! Okno beží s právami prihláseného konta. Zatiaľ iba ukáže názov a verziu, nič nenastavuje.
//! Ten istý súbor spustený cez UAC je skrytá časť s právami správcu, pozri `zora-helper`.

// V hotovom programe sa vedľa okna neotvorí čierne okno príkazového riadka.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

/// Údaje o programe, ktoré okno zobrazí.
#[derive(serde::Serialize)]
struct AppInfo {
    version: &'static str,
}

/// Jediný zdroj verzie je `Cargo.toml`, aby sa okno a program nikdy nelíšili.
#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
    }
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
    let _window = match prepare() {
        Ok(window) => window,
        Err(code) => return code,
    };
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info])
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
    use super::*;

    const CONFIG: &str = include_str!("../tauri.conf.json");
    const CAPABILITY: &str = include_str!("../capabilities/main.json");
    const PAGE: &str = include_str!("../ui/index.html");

    #[test]
    fn version_comes_from_cargo() {
        assert_eq!(app_info().version, env!("CARGO_PKG_VERSION"));
        // verzia v nastavení okna by sa mohla rozísť s Cargo.toml
        assert!(!CONFIG.contains("\"version\""));
    }

    #[test]
    fn window_stays_locked_down() {
        assert!(CONFIG.contains(r#""default-src": "'none'""#));
        assert!(!CONFIG.contains("unsafe-"));
        assert!(!CONFIG.contains("dangerous"));
        assert!(CONFIG.contains(r#""freezePrototype": true"#));
        assert!(CAPABILITY.contains(r#""permissions": ["allow-app-info"]"#));
    }

    #[test]
    fn page_has_no_inline_code_or_remote_content() {
        assert!(!PAGE.contains("<style") && !PAGE.contains("style="));
        assert!(!PAGE.contains("onclick") && !PAGE.contains("http"));
        assert_eq!(PAGE.matches("<script").count(), 1);
        assert!(PAGE.contains(r#"<script src="main.js" defer></script>"#));
    }
}
