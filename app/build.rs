//! Pripraví okno: oprávnenia jeho príkazov a údaje, ktoré Windows ukazuje o súbore `Zora.exe`.

/// Jediné príkazy, ktoré smie okno volať. Povoľuje ich `capabilities/main.json`.
const COMMANDS: &[&str] = &[
    "overview",
    "inspect",
    "apply",
    "last",
    "undo",
    "stop",
    "added",
    "uninstall",
    "removed",
    "restore",
    "show_log",
    "profiles",
    "load_profile",
    "save_profile",
    "audit",
    "comparison",
    "startup_programs",
    "signature",
    "open_settings",
    "restart",
    "note_activity",
    "keep_diary",
    "clear_diaries",
    "preview_report",
    "save_report",
    "check_version",
    "fetch_version",
    "skip_version",
    "keep_checking",
    "show_release",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS))
        .windows_attributes(
            tauri_build::WindowsAttributes::new().app_manifest(include_str!("zora.manifest")),
        );
    println!("cargo::rerun-if-changed=zora.manifest");
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("príprava okna zlyhala: {error:#}");
    }
}
