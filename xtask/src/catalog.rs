//! Kontrola katalógu volieb a zoznamu programov: súbory sú správne a presne tie, ktoré sa zabudujú do
//! programu.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use zora_core::catalog::{EMBEDDED, Problem, load};
use zora_core::programs::{self, EMBEDDED as PROGRAMS};

use crate::Outcome;
use crate::report::Finding;

/// Overí priečinok `catalog/`.
pub fn check(root: &Path) -> Result<Outcome, String> {
    let files = read_folder(&root.join("catalog"))?;
    let mut findings = compare_with_embedded(&files, &[EMBEDDED, &[PROGRAMS]].concat());
    // Zoznam programov má iný tvar než voľby.
    let is_programs = |name: &String| name == PROGRAMS.0;
    let settings = files.iter().filter(|(name, _)| !is_programs(name));
    let settings = settings.map(|(name, text)| (name.as_str(), text.as_str()));
    let (mut count, mut programs) = (0, 0);
    let mut problems = Vec::new();
    match load(settings) {
        Ok(catalog) => count = catalog.settings.len(),
        Err(found) => problems.extend(found),
    }
    let list = files.get(PROGRAMS.0).map_or("", String::as_str);
    match programs::load(PROGRAMS.0, list) {
        Ok(list) => programs = list.programs.len(),
        Err(found) => problems.extend(found),
    }
    findings.extend(problems.into_iter().map(|problem| finding(problem, &files)));
    Ok(Outcome {
        findings,
        summary: format!(
            "súborov {}, správnych nastavení {count}, programov {programs}",
            files.len()
        ),
    })
}

fn finding(problem: Problem, files: &BTreeMap<String, String>) -> Finding {
    // Označenie nastavenia býva v súbore práve raz, takže podľa neho nájdeme riadok.
    let line = problem.line.or_else(|| {
        let id = format!("\"{}\"", problem.setting.as_ref()?);
        let text = files.get(&problem.file)?;
        text.lines().position(|l| l.contains(&id)).map(|i| i + 1)
    });
    let message = match &problem.setting {
        Some(setting) => format!("[{setting}] {}", problem.message),
        None => problem.message,
    };
    Finding {
        line,
        ..Finding::in_file(&problem.file, message)
    }
}

fn read_folder(folder: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    let entries = fs::read_dir(folder).map_err(|e| format!("priečinok catalog: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("priečinok catalog: {e}"))?;
        let name = format!("catalog/{}", entry.file_name().to_string_lossy());
        let text = fs::read_to_string(entry.path()).map_err(|e| format!("{name}: {e}"))?;
        files.insert(name, text);
    }
    Ok(files)
}

fn compare_with_embedded(
    files: &BTreeMap<String, String>,
    embedded: &[(&str, &str)],
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (name, text) in files {
        match embedded.iter().find(|(e, _)| e == name) {
            None => findings.push(Finding::in_file(
                name,
                "súbor nie je zabudovaný v programe, chýba v zozname EMBEDDED".to_owned(),
            )),
            Some((_, built_in)) if built_in != text => findings.push(Finding::in_file(
                name,
                "zabudovaný obsah sa líši od súboru, program treba zostaviť znova".to_owned(),
            )),
            Some(_) => {}
        }
    }
    for (name, _) in embedded {
        if !files.contains_key(*name) {
            findings.push(Finding::in_file(
                name,
                "súbor v priečinku catalog chýba".to_owned(),
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_catalog_passes() {
        let outcome = check(&crate::repository_root()).unwrap();
        assert_eq!(outcome.findings, []);
    }

    #[test]
    fn differences_from_the_program_are_found() {
        let files = BTreeMap::from([
            ("catalog/a.json".to_owned(), "nové".to_owned()),
            ("catalog/b.json".to_owned(), "x".to_owned()),
        ]);
        let embedded = [("catalog/a.json", "staré"), ("catalog/c.json", "x")];
        let found = compare_with_embedded(&files, &embedded);
        let names: Vec<_> = found.iter().filter_map(|f| f.file.as_deref()).collect();
        assert_eq!(
            names,
            ["catalog/a.json", "catalog/b.json", "catalog/c.json"]
        );
    }
}
