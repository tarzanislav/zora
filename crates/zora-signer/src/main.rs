//! `Zora-podpis.exe`: príkazy, ktoré volajú skripty vlastníka. Na výstup ide iba to, čo skript číta,
//! vety pre človeka a otázky idú na chybový výstup.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use zora_core::signed::{Keys, MAX_LIST};
use zora_signer::keys::{Key, Kind, store};
use zora_signer::{System, backup, sign};

const HELP: &str = "\
Zora-podpis: nástroj vlastníka na podpis vydania ZORY. Volajú ho skripty v priečinku nastroje.

  kluc <p384|slhdsa> <priečinok>        vytvorí tajný kľúč v súbore a vypíše jeho verejný kľúč
  zaloha <priečinok> <iný disk>         zazálohuje všetky kľúče pod heslom a zálohu skúšobne otvorí
  obnova <súbor zálohy> <priečinok>     obnoví kľúče zo zálohy
  podpis <verejné kľúče> <hlavny|zalozny> <priečinok> <zoznam> <nový súbor podpisu> [podpis P-384]
                                        podpíše zoznam vydania; podpis P-384 z hardvérového kľúča urobí
                                        Windows, bez neho sa použije kľúč zo súboru
  over <verejné kľúče> <zoznam> <súbor podpisu>
                                        overí podpis kódom ZORY a vypíše, ktorá dvojica podpísala

Existujúci súbor nikdy neprepíše. Heslo si vypýta, na príkazovom riadku ho neprijme.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("CHYBA: {error}.");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // Skôr, než sa pracovný priečinok presunie do systémového.
    let here = env::current_dir();
    let system = system()?;
    let mut args = Vec::new();
    for arg in env::args_os().skip(1) {
        args.push(arg.into_string().map_err(|_| "parameter nie je text")?);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let here = here.map_err(|error| format!("pracovný priečinok: {error}"))?;
    let path = |arg: &str| here.join(arg);
    match args[..] {
        ["kluc", kind, folder] => {
            let kind = Kind::named(kind).ok_or("druh kľúča je p384 alebo slhdsa")?;
            let key = Key::new(system, kind)?;
            let file = store(system, &path(folder), &key)?;
            eprintln!("Tajný kľúč je v súbore {}.", file.display());
            println!("{}", key.public());
        }
        ["zaloha", folder, target] => {
            let (file, count) = backup::create(system, &path(folder), &path(target))?;
            eprintln!(
                "Záloha je v súbore {}. Počet kľúčov: {count}. Skúšobné otvorenie sa podarilo.",
                file.display()
            );
        }
        ["obnova", file, folder] => {
            for (kind, public) in backup::restore(system, &path(file), &path(folder))? {
                println!("{} {public}", kind.name());
            }
        }
        ["podpis", keys, name, folder, list, out, ref rest @ ..] if rest.len() <= 1 => {
            let keys = read_keys(&path(keys))?;
            let list = read(&path(list), MAX_LIST)?;
            let hardware = rest.first().copied();
            let signature = sign::sign(system, &keys, name, &path(folder), &list, hardware)?;
            create(&path(out), signature.as_bytes())?;
        }
        ["over", keys, list, signature] => {
            let keys = read_keys(&path(keys))?;
            let list = read(&path(list), MAX_LIST)?;
            let signature = read(&path(signature), zora_core::signed::SIGNATURE_SIZE)?;
            println!("{}", sign::verify(&keys, &list, &signature)?);
        }
        ["help" | "--help" | "-h"] => println!("{HELP}"),
        _ => {
            eprintln!("{HELP}");
            return Err("nesprávny príkaz".to_owned());
        }
    }
    Ok(())
}

#[cfg(windows)]
fn system() -> Result<&'static dyn System, String> {
    zora_win::process::harden().map_err(|error| error.to_string())?;
    Ok(&zora_signer::windows::ThisComputer)
}

#[cfg(not(windows))]
fn system() -> Result<&'static dyn System, String> {
    Err("tajné kľúče vie chrániť iba Windows".to_owned())
}

fn read_keys(path: &Path) -> Result<Keys, String> {
    let shown = |error: String| format!("{}: {error}", path.display());
    let text = fs::read_to_string(path).map_err(|error| shown(error.to_string()))?;
    let keys = Keys::parse(&text).map_err(|error| shown(error.to_owned()))?;
    for (name, pair) in sign::NAMES.iter().zip(keys.as_slice()) {
        let wrong = |error| shown(format!("dvojica „{name}“: {error}"));
        pair.check().map_err(wrong)?;
    }
    Ok(keys)
}

/// Prečíta malý súbor. Dlhší než `max` je chyba.
fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let shown = |error: String| format!("{}: {error}", path.display());
    let size = fs::metadata(path).map_err(|error| shown(error.to_string()))?;
    if size.len() > max as u64 {
        return Err(shown("súbor je príliš dlhý".to_owned()));
    }
    fs::read(path).map_err(|error| shown(error.to_string()))
}

fn create(path: &PathBuf, content: &[u8]) -> Result<(), String> {
    let shown = |error| format!("{}: {error}", path.display());
    let mut file = File::create_new(path).map_err(shown)?;
    let written = file.write_all(content).and_then(|()| file.sync_all());
    written.map_err(shown)
}
