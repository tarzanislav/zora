//! Kontroly ZORY. Spúšťajú sa príkazom `cargo xtask <kontrola>`, rovnako u vývojára aj na GitHube.

mod catalog;
mod package;
mod pe;
mod privacy;
mod release;
mod report;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use report::Finding;

const HELP: &str = "\
Použitie: cargo xtask <kontrola>

  privacy             únik osobných a sieťových údajov, zakázané súbory
  catalog             správnosť katalógu nastavení a či nechýba voľba zo staršej verzie
  package <súbor> [x64|arm64]
                      stiahnutý balík programu bez pevného odtlačku podľa pravidiel zo zoznamu a kto ho
                      podpísal (iba Windows)
  verify-exe <cesta>  ochrany zostaveného súboru Zora.exe a jeho pečiatka: verzia, commit, značka vydania,
                      adresa vydaní a verejné kľúče
  all [cesta]         všetko naraz; Zora.exe iba vtedy, keď je uvedená cesta
  release <značka>    pred zostavením vydania: značka, kľúče a ich zmena, zoznam zmien a vzorky (iba Windows)
  signed <priečinok>  podpísané vydanie tak, ako ho overí nová aj predošlá ZORA (iba Windows)

Súkromný zoznam zakázaných slov (jedno na riadok) sa použije, keď je cesta k nemu v premennej
prostredia ZORA_FORBIDDEN_WORDS. Slová zo zoznamu sa nikdy nevypíšu.";

/// Výsledok kontroly: nájdené chyby a veta o tom, čo sa skontrolovalo.
pub struct Outcome {
    findings: Vec<Finding>,
    summary: String,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = repository_root();
    let ok = match args[..] {
        ["privacy"] => run("privacy", privacy::check(&root)),
        ["catalog"] => run("catalog", catalog::check(&root)),
        ["package", path] => run("package", package::check(Path::new(path), None)),
        ["package", path, processor] => {
            run("package", package::check(Path::new(path), Some(processor)))
        }
        ["verify-exe", path] => run_program_checks(&root, Path::new(path)),
        ["release", tag] => run("release", release::before_build(&root, tag)),
        ["signed", folder] => run("signed", release::signed(&root, Path::new(folder))),
        ["all"] => {
            let ok = run_repository_checks(&root);
            println!("verify-exe: preskočené, cesta k Zora.exe nebola uvedená");
            ok
        }
        ["all", path] => {
            // bez skráteného vyhodnotenia: ukázať sa majú chyby všetkých kontrol
            let repository = run_repository_checks(&root);
            run_program_checks(&root, Path::new(path)) && repository
        }
        ["help" | "--help" | "-h"] => {
            println!("{HELP}");
            true
        }
        _ => {
            eprintln!("{HELP}");
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run_repository_checks(root: &Path) -> bool {
    let privacy = run("privacy", privacy::check(root));
    run("catalog", catalog::check(root)) && privacy
}

fn run_program_checks(root: &Path, path: &Path) -> bool {
    let protection = run("verify-exe", pe::check(path));
    run("stamp", release::program(root, path)) && protection
}

/// Vypíše výsledok. Kontrola, ktorá sa nedala dokončiť, je neúspešná.
fn run(name: &str, result: Result<Outcome, String>) -> bool {
    match result {
        Ok(outcome) => {
            for finding in &outcome.findings {
                finding.print();
            }
            if outcome.findings.is_empty() {
                println!("{name}: v poriadku – {}", outcome.summary);
                true
            } else {
                println!(
                    "{name}: počet chýb {} – {}",
                    outcome.findings.len(),
                    outcome.summary
                );
                false
            }
        }
        Err(message) => {
            Finding::general(format!("{name}: kontrola sa nedala dokončiť: {message}")).print();
            false
        }
    }
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask je v koreni repozitára")
        .to_path_buf()
}
