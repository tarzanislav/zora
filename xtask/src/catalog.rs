//! Kontrola katalógu a šablón: súbory sú správne a presne tie, ktoré sa zabudujú do programu.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use zora_core::catalog::{EMBEDDED, load};
use zora_core::templates::{self, EMBEDDED as TEMPLATES};

use crate::Outcome;
use crate::release::samples;
use crate::report::Finding;

/// Overí priečinok `catalog/`.
pub fn check(root: &Path) -> Result<Outcome, String> {
    let files = read_folder(&root.join("catalog"))?;
    let mut findings = compare_with_embedded(&files, &[EMBEDDED, &[TEMPLATES]].concat());
    // Šablóny majú iný tvar než voľby a overujú sa až proti hotovému katalógu.
    let settings = files.iter().filter(|(name, _)| *name != TEMPLATES.0);
    let settings = settings.map(|(name, text)| (name.as_str(), text.as_str()));
    let released = samples(root)?;
    let (mut count, mut templates) = (0, 0);
    let checked = load(settings).and_then(|catalog| {
        count = catalog.settings.len();
        let has = |id: &String| catalog.settings.iter().any(|setting| setting.id == *id);
        for (version, settings) in &released {
            findings.extend(settings.iter().filter(|id| !has(id)).map(|id| {
                Finding::general(format!(
                    "voľba {id} z verzie {version} v katalógu chýba, jej zmeny by sa nedali vrátiť"
                ))
            }));
        }
        let text = files.get(TEMPLATES.0).map_or("", String::as_str);
        templates::load(TEMPLATES.0, text, &catalog.settings)
    });
    match checked {
        Ok(all) => templates = all.templates.len(),
        Err(problems) => findings.extend(problems.into_iter().map(|problem| {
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
        })),
    }
    Ok(Outcome {
        findings,
        summary: format!(
            "súborov {}, správnych nastavení {count}, šablón {templates}",
            files.len()
        ),
    })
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
