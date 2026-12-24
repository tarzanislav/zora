//! Kontrola súkromia: nič, čo prezrádza ľudí, sieť alebo heslá, sa nesmie zverejniť.
//!
//! Prehľadá súbory, ktoré git sleduje alebo by ich pridal, a správy, mená a adresy vo všetkých
//! commitoch aktuálnej vetvy. Neprehľadáva staré verzie súborov v histórii.

mod detect;
mod files;
mod narrowing;
mod versions;
mod words;

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::Outcome;
use crate::report::{Finding, notice};
use detect::Kind;
use words::Words;

/// Premenná prostredia s cestou k súkromnému zoznamu zakázaných slov.
const WORDS_VARIABLE: &str = "ZORA_FORBIDDEN_WORDS";

/// Skontroluje celý repozitár.
pub fn check(root: &Path) -> Result<Outcome, String> {
    let words = match std::env::var_os(WORDS_VARIABLE).filter(|path| !path.is_empty()) {
        Some(path) => Words::read(Path::new(&path))?,
        None => {
            notice(&format!(
                "privacy: súkromný zoznam slov sa nepoužil ({WORDS_VARIABLE} nie je nastavená)"
            ));
            Words::default()
        }
    };
    check_with(root, &words)
}

fn check_with(root: &Path, words: &Words) -> Result<Outcome, String> {
    let paths = listed_files(root)?;
    let mut findings = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        check_file(root, path, index + 1, words, &mut findings);
    }
    let commits = commits(root)?;
    for commit in &commits {
        check_commit(commit, words, &mut findings);
        check_commit_wording(commit, &mut findings);
    }
    Ok(Outcome {
        findings,
        summary: format!(
            "súborov {}, commitov {}, súkromných slov {}",
            paths.len(),
            commits.len(),
            words.len()
        ),
    })
}

fn check_file(root: &Path, path: &str, number: usize, words: &Words, out: &mut Vec<Finding>) {
    // Názov súboru môže byť sám únikom, vtedy sa nesmie objaviť ani vo výpise.
    let leaks = !words.found_in(path).is_empty() || !detect::scan(path, Kind::Text).is_empty();
    let shown = if leaks {
        format!("(súbor č. {number}, názov skrytý)")
    } else {
        path.to_owned()
    };
    if leaks {
        out.push(Finding::in_file(
            &shown,
            "citlivý údaj v názve súboru".to_owned(),
        ));
    }
    if let Some(reason) = files::forbidden(path) {
        out.push(Finding::in_file(&shown, reason.to_owned()));
    }
    if narrowing::found_in(path) {
        out.push(Finding::in_file(&shown, narrowing::MESSAGE.to_owned()));
    }
    let full = root.join(path);
    match fs::symlink_metadata(&full) {
        // súbor zmazaný na disku, ale ešte nie v gite
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Ok(data) if data.is_file() => {}
        _ => {
            out.push(Finding::in_file(&shown, "nie je to bežný súbor".to_owned()));
            return;
        }
    }
    let text = match fs::read(&full).map(String::from_utf8) {
        Ok(Ok(text)) => versions::hide(path, text),
        Ok(Err(_)) if files::may_be_binary(path) => return,
        Ok(Err(_)) => {
            let message = "súbor nie je text v UTF-8, obsah sa nedá skontrolovať";
            out.push(Finding::in_file(&shown, message.to_owned()));
            return;
        }
        Err(e) => {
            let message = format!("súbor sa nedá prečítať: {}", e.kind());
            out.push(Finding::in_file(&shown, message));
            return;
        }
    };
    check_text(&text, kind_of(path), words, |line, column, message| {
        out.push(Finding {
            file: Some(shown.clone()),
            line: Some(line),
            column,
            message,
        });
    });
    for (index, line) in text.lines().enumerate() {
        if narrowing::found_in(line) {
            out.push(Finding {
                line: Some(index + 1),
                ..Finding::in_file(&shown, narrowing::MESSAGE.to_owned())
            });
        }
    }
}

fn check_commit(commit: &Commit, words: &Words, out: &mut Vec<Finding>) {
    check_text(&commit.text, Kind::Text, words, |line, _, message| {
        // prvé dva riadky sú autor a odosielateľ, za nimi nasleduje správa
        let place = match line {
            1 => "autor".to_owned(),
            2 => "odosielateľ".to_owned(),
            n => format!("riadok správy {}", n - 2),
        };
        out.push(Finding::general(format!(
            "commit {}, {place}: {message}",
            commit.short()
        )));
    });
}

/// Iba správa, nie mená ľudí v prvých dvoch riadkoch.
fn check_commit_wording(commit: &Commit, out: &mut Vec<Finding>) {
    for (index, line) in commit.text.lines().skip(2).enumerate() {
        if narrowing::found_in(line) {
            out.push(Finding::general(format!(
                "commit {}, riadok správy {}: {}",
                commit.short(),
                index + 1,
                narrowing::MESSAGE
            )));
        }
    }
}

fn check_text(
    text: &str,
    kind: Kind,
    words: &Words,
    mut report: impl FnMut(usize, Option<usize>, String),
) {
    for (index, line) in text.lines().enumerate() {
        for hit in detect::scan(line, kind) {
            report(index + 1, Some(hit.column), hit.what.message().to_owned());
        }
        for word in words.found_in(line) {
            report(
                index + 1,
                None,
                format!("zakázané slovo z riadka {word} súkromného zoznamu"),
            );
        }
    }
}

fn kind_of(path: &str) -> Kind {
    if path == "Cargo.lock" {
        return Kind::Lock;
    }
    match path.rsplit_once('.') {
        Some((_, "rs" | "js" | "css" | "html" | "py")) => Kind::Code,
        _ => Kind::Text,
    }
}

struct Commit {
    hash: String,
    text: String,
}

impl Commit {
    fn short(&self) -> &str {
        self.hash.get(..10).unwrap_or(&self.hash)
    }
}

fn listed_files(root: &Path) -> Result<Vec<String>, String> {
    let output = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut paths: Vec<String> = output
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect();
    paths.sort();
    // súbor s nevyriešeným zlúčením je v zozname viackrát
    paths.dedup();
    Ok(paths)
}

fn commits(root: &Path) -> Result<Vec<Commit>, String> {
    // Úplne nový repozitár ešte nemá žiadny commit.
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    if git(root, &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        return Err("história je skrátená, stiahni ju celú (fetch-depth: 0)".to_owned());
    }
    let format = "--format=%H%n%an <%ae>%n%cn <%ce>%n%B";
    let output = git(root, &["log", "-z", format, "HEAD"])?;
    Ok(output
        .split('\0')
        .filter_map(|record| record.split_once('\n'))
        .map(|(hash, text)| Commit {
            hash: hash.to_owned(),
            text: text.to_owned(),
        })
        .collect())
}

pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("git sa nedá spustiť: {}", e.kind()))?;
    if !output.status.success() {
        return Err(format!("git {} skončil chybou", args[0]));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests;
