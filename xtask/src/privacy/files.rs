//! Ktoré súbory do repozitára nepatria už podľa názvu a umiestnenia.

/// Jediné povolené súbory JSON. Rovnaký zoznam má `.gitignore`.
const ALLOWED_JSON: &[&str] = &[
    "Zora.priklad.json",
    "catalog/*.json",
    "app/tauri.conf.json",
    "app/capabilities/*.json",
    "crates/zora-core/tests/vzorky/*/*.json",
    "crates/zora-sign/tests/*/*.json",
];
const ICONS: &str = "app/icons/";
const UI: &str = "app/ui/";

const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "icns", "tif", "tiff", "heic", "avif", "pdf",
];
const KEYS: &[&str] = &[
    "key", "pem", "pfx", "p12", "snk", "kdbx", "rdp", "kluc", "zaloha",
];
const PROGRAMS: &[&str] = &["exe", "dll", "msi", "zip", "7z", "rar", "iso"];

/// Vráti dôvod, prečo súbor do repozitára nepatrí.
pub fn forbidden(path: &str) -> Option<&'static str> {
    let lower = path.to_lowercase();
    let (folders, name) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e);

    if extension == "log" || folders.split('/').any(|f| f == "logy" || f == "logs") {
        return Some("záznam z behu do repozitára nepatrí");
    }
    if extension == "json" && !ALLOWED_JSON.iter().any(|allowed| matches(path, allowed)) {
        return Some("súbor JSON nie je v zozname povolených, môže to byť profil s údajmi");
    }
    if IMAGES.contains(&extension) && !path.starts_with(ICONS) {
        return Some("obrázok mimo priečinka ikon, môže to byť snímka obrazovky");
    }
    if extension == "svg" && !path.starts_with(ICONS) && !path.starts_with(UI) {
        return Some("obrázok mimo priečinka ikon a okna");
    }
    if KEYS.contains(&extension) || name == ".env" || name.starts_with(".env.") {
        return Some("súbor s kľúčom, heslom alebo pripojením");
    }
    if PROGRAMS.contains(&extension) {
        return Some("hotový program alebo archív do repozitára nepatrí");
    }
    None
}

/// Či súbor smie byť iný ako textový. Obsah iných netextových súborov by sa nedal skontrolovať.
pub fn may_be_binary(path: &str) -> bool {
    path.starts_with(ICONS) && (path.ends_with(".png") || path.ends_with(".ico"))
}

/// Vzor, v ktorom hviezdička zastupuje časť názvu, nikdy nie lomku. V jednom názve je najviac jedna.
fn matches(path: &str, pattern: &str) -> bool {
    let fits = |(name, pattern): (&str, &str)| match pattern.split_once('*') {
        None => name == pattern,
        Some((start, end)) => name
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(end))
            .is_some_and(|middle| !middle.is_empty()),
    };
    path.split('/').count() == pattern.split('/').count()
        && path.split('/').zip(pattern.split('/')).all(fits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_files_are_found() {
        for path in [
            "Zora.json",
            "pocitace.JSON",
            "docs/profil.json",
            "catalog/stare/a.json",
            "crates/zora-core/tests/vzorky/a.json",
            "crates/zora-core/tests/vzorky/0.0.1/a/b.json",
            "crates/zora-core/tests/0.0.1/a.json",
            "snimka.png",
            "docs/okno.PNG",
            "app/ui/foto.jpg",
            "docs/nakres.svg",
            "docs/navod.pdf",
            "beh.log",
            "logy/PC-01.txt",
            "docs/logs/a.txt",
            "podpis.key",
            "podpis.pfx",
            "slhdsa-0123456789abcdef.kluc",
            "ZORA-podpis/zora-kluce-2027-01-01.zaloha",
            ".env",
            "app/.env.local",
            "Zora.exe",
            "zaloha.zip",
        ] {
            assert!(forbidden(path).is_some(), "{path}");
        }
    }

    #[test]
    fn project_files_are_allowed() {
        for path in [
            "Zora.priklad.json",
            "catalog/pocitac.json",
            "app/tauri.conf.json",
            "app/capabilities/main.json",
            "crates/zora-core/tests/vzorky/0.0.1/konto-1.json",
            "app/icons/icon.png",
            "app/icons/icon.ico",
            "app/ui/slnko.svg",
            "xtask/src/catalog.rs",
            "docs/katalog.md",
            "Cargo.lock",
            "LICENSE",
        ] {
            assert_eq!(forbidden(path), None, "{path}");
        }
    }

    #[test]
    fn only_icons_may_be_binary() {
        assert!(may_be_binary("app/icons/icon.ico"));
        assert!(!may_be_binary("app/icons/ikona.py"));
        assert!(!may_be_binary("docs/data.bin"));
    }
}
