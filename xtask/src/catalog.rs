//! Kontrola katalógu volieb, šablón a zoznamov programov a aplikácií: súbory sú správne a presne tie,
//! ktoré sa zabudujú do programu. Aplikácia, ktorú ZORA odobrať nesmie, je tu chyba.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use zora_core::apps::{self, EMBEDDED as APPS};
use zora_core::catalog::{EMBEDDED, Problem, load};
use zora_core::programs::{self, Age, Day, EMBEDDED as PROGRAMS, Program};
use zora_core::templates::{self, EMBEDDED as TEMPLATES};

use crate::Outcome;
use crate::release::samples;
use crate::report::{Finding, notice};

/// O koľko dní skôr než človeku v okne sa starnúci údaj o programe ukáže tu.
const AHEAD: u32 = 30;

/// Overí priečinok `catalog/`.
pub fn check(root: &Path) -> Result<Outcome, String> {
    let files = read_folder(&root.join("catalog"))?;
    let embedded = [EMBEDDED, &[TEMPLATES, PROGRAMS, APPS]].concat();
    let mut findings = compare_with_embedded(&files, &embedded);
    let text = |name: &str| files.get(name).map_or("", String::as_str);
    // Šablóny, programy a aplikácie majú iný tvar než voľby; šablóny sa overujú až proti hotovému
    // katalógu.
    let settings = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .filter(|(name, _)| ![TEMPLATES.0, PROGRAMS.0, APPS.0].contains(name));
    let (mut count, mut templates, mut programs, mut removable) = (0, 0, 0, 0);
    let mut problems = Vec::new();
    let released = samples(root)?;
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
        templates::load(TEMPLATES.0, text(TEMPLATES.0), &catalog.settings)
    });
    match checked {
        Ok(all) => templates = all.templates.len(),
        Err(found) => problems.extend(found),
    }
    match programs::load(PROGRAMS.0, text(PROGRAMS.0)) {
        Ok(list) => {
            programs = list.programs.len();
            for text in aging(&list.programs, Day::today()) {
                notice(&text);
            }
        }
        Err(found) => problems.extend(found),
    }
    match apps::load(APPS.0, text(APPS.0)) {
        Ok(list) => removable = list.len(),
        Err(found) => problems.extend(found),
    }
    findings.extend(problems.into_iter().map(|problem| finding(problem, &files)));
    Ok(Outcome {
        findings,
        summary: format!(
            "súborov {}, správnych nastavení {count}, šablón {templates}, programov {programs}, \
             aplikácií na odobratie {removable}",
            files.len()
        ),
    })
}

/// Programy, ktoré treba znova overiť. Je to upozornenie, nie chyba: samo plynutie času nesmie zastaviť
/// opravu niečoho iného.
fn aging(programs: &[Program], today: Day) -> Vec<String> {
    let later = Day(today.0.saturating_add(AHEAD));
    let old = programs.iter().filter(|p| p.age(later) != Age::Fresh);
    let text = |program: &Program| {
        let days = today.0.saturating_sub(program.verified.0);
        format!(
            "[{}] verzia {} je overená pred {days} dňami; over ju znova alebo vymeň za novšiu, inak ju \
             ZORA prestane inštalovať",
            program.id, program.version
        )
    };
    old.map(text).collect()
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

    /// Kontrola zakázaných balíkov nesmie prepustiť súbor, ktorý sa ešte ani nezabudoval.
    #[test]
    fn protected_app_is_found_with_its_line() {
        let family = "Clipchamp.Clipchamp_yxz26nhyzhsrt";
        let text = APPS
            .1
            .replace(family, "Microsoft.WindowsStore_8wekyb3d8bbwe");
        let files = BTreeMap::from([(APPS.0.to_owned(), text.clone())]);
        let problem = apps::load(APPS.0, &text).unwrap_err().remove(0);
        let found = finding(problem, &files);
        assert!(found.message.contains("nesmie"), "{found:?}");
        let line = text.lines().nth(found.line.unwrap() - 1).unwrap();
        assert!(line.contains("aplikacia.clipchamp"));
    }

    #[test]
    fn aging_program_is_told_before_the_window_tells_it() {
        let programs = programs::embedded().unwrap().programs;
        // Program, ktorý sa sám neaktualizuje, starne skôr.
        let first = programs.iter().find(|p| !p.updates_itself).unwrap();
        let after = |days: u32| {
            let one = std::slice::from_ref(first);
            aging(one, Day(first.verified.0 + days))
        };
        assert!(after(30).is_empty());
        for days in [31, 60, 121] {
            let told = after(days);
            assert!(told[0].contains(&format!("pred {days} dňami")), "{told:?}");
        }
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
