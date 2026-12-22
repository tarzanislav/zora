//! Katalóg nastavení: čo všetko ZORA vie zmeniť.
//!
//! Katalóg je zoznam údajov, nie príkazov. Pozná iba pevnú sadu operácií ([`Operation`]), takže
//! doň nemožno pridať spustenie ľubovoľného programu. Súbory `catalog/*.json` sa pri zostavení
//! zabudujú do programu; za behu sa žiadny katalóg z disku nečíta.

mod model;
mod validate;

pub use model::{
    CatalogFile, Edition, ExplorerOperation, ExplorerOption, Hive, Operation, PowerOperation,
    RegistryData, RegistryOperation, Restart, Scope, ServiceOperation, ServiceStart, Setting,
    SpecialOperation, SystemParameterOperation, TimeZoneOperation, VisualEffect,
};
pub use validate::{Problem, validate};
pub(crate) use validate::{is_guid, is_time_zone_id};

/// Podporovaná verzia formátu súborov katalógu.
pub const FORMAT: u32 = 1;

/// Súbory katalógu zabudované do programu: cesta v repozitári a obsah.
///
/// Zoznam je zámerne ručný. `cargo xtask catalog` stráži, že zodpovedá priečinku `catalog/`.
pub const EMBEDDED: &[(&str, &str)] = &[
    (
        "catalog/konto.json",
        include_str!("../../../../catalog/konto.json"),
    ),
    (
        "catalog/pocitac.json",
        include_str!("../../../../catalog/pocitac.json"),
    ),
];

/// Prečíta jeden súbor katalógu. Neznáme pole, chýbajúce pole aj nesprávny typ sú chyba.
pub fn parse(file: &str, text: &str) -> Result<CatalogFile, Problem> {
    let parsed: CatalogFile = serde_json::from_str(text).map_err(|error| Problem {
        file: file.to_owned(),
        setting: None,
        line: Some(error.line()),
        message: format!("súbor sa nedá prečítať: {error}"),
    })?;
    if parsed.format != FORMAT {
        return Err(Problem {
            file: file.to_owned(),
            setting: None,
            line: None,
            message: format!("neznáma verzia formátu {}, čakám {FORMAT}", parsed.format),
        });
    }
    Ok(parsed)
}

/// Prečíta a overí katalóg zložený z viacerých súborov. Vráti buď celý správny katalóg, alebo
/// všetky nájdené chyby – čiastočne správny katalóg sa nikdy nepoužije.
pub fn load<'a>(
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<Setting>, Vec<Problem>> {
    let mut parsed = Vec::new();
    let mut problems = Vec::new();
    for (file, text) in files {
        match parse(file, text) {
            Ok(catalog) => parsed.push((file, catalog)),
            Err(problem) => problems.push(problem),
        }
    }
    problems.extend(validate(&parsed));
    if problems.is_empty() {
        Ok(parsed.into_iter().flat_map(|(_, c)| c.settings).collect())
    } else {
        Err(problems)
    }
}

/// Katalóg zabudovaný v tomto programe.
pub fn embedded() -> Result<Vec<Setting>, Vec<Problem>> {
    load(EMBEDDED.iter().copied())
}
