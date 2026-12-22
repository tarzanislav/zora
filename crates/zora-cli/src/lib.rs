//! Textový režim ZORY na spustenie bez okna, napríklad na mnohých počítačoch naraz.
//!
//! Zatiaľ ho používa iba vývojový program `zora-cli`. Neskôr ho spustí ten istý `Zora.exe`.

use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use zora_core::apply::{Outcome, apply};
use zora_core::catalog::{Restart, Setting, embedded};
use zora_core::describe::describe;
use zora_core::plan::{Status, plan};
use zora_core::record::{Change, Record};
use zora_core::revert::{RevertOutcome, revert};
use zora_core::state::State;
use zora_core::system::System;

const HELP: &str = "\
Použitie: zora-cli <príkaz>

  ukaz [id…]                  ukáže dnešný stav a čo by sa zmenilo; nič nemení (predvolené)
  nastav <id…> [--naozaj]     nastaví vybrané voľby a uloží záznam na vrátenie
  vrat <súbor> [--naozaj]     vráti zmeny podľa záznamu

Bez --naozaj sa iba ukáže, čo by sa stalo.";

const REALLY: &str = "--naozaj";
const ONLY_SHOWN: &str = "Nič sa nezmenilo. Ak to chceš naozaj vykonať, pridaj --naozaj.";

/// Vykoná príkaz. `folder` je priečinok na záznamy. Vráti, či sa všetko podarilo.
pub fn run(
    args: &[String],
    system: &mut dyn System,
    folder: &Path,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let really = args.iter().any(|arg| arg == REALLY);
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != REALLY)
        .collect();
    if let Some(unknown) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!("Neznámy prepínač {unknown}\n\n{HELP}"));
    }
    let catalog = embedded().map_err(|problems| {
        let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
        format!("Katalóg je chybný:\n{}", lines.join("\n"))
    })?;
    let done = match args[..] {
        [] | ["ukaz"] if !really => show(system, catalog.iter(), out),
        ["ukaz", ref ids @ ..] if !really => show(system, select(&catalog, ids)?, out),
        ["nastav", ref ids @ ..] if !ids.is_empty() => {
            let settings = select(&catalog, ids)?;
            if really {
                set(system, &settings, folder, out)
            } else {
                show(system, settings, out)
                    .and_then(|ok| writeln!(out, "{ONLY_SHOWN}").map(|()| ok))
            }
        }
        ["vrat", file] => {
            let record = Record::load(Path::new(file))?;
            if really {
                undo(system, &catalog, &record, out)
            } else {
                show_undo(&record, out)
            }
        }
        _ => return Err(HELP.to_owned()),
    };
    done.map_err(|error| format!("Výpis sa nepodaril: {error}"))
}

/// Nájde voľby podľa označení. Pri neznámom označení sa nevykoná nič.
fn select<'a>(catalog: &'a [Setting], ids: &[&str]) -> Result<Vec<&'a Setting>, String> {
    ids.iter()
        .map(|id| {
            catalog
                .iter()
                .find(|setting| setting.id == *id)
                .ok_or_else(|| format!("Voľba {id} v katalógu nie je"))
        })
        .collect()
}

fn show<'a>(
    system: &dyn System,
    settings: impl IntoIterator<Item = &'a Setting>,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let mut ok = true;
    for item in plan(system, settings) {
        title(item.setting, out)?;
        match &item.status {
            Status::Change(changes) => {
                writeln!(out, "  zmení sa{}", restart(item.setting))?;
                for change in changes {
                    write_change(change, &change.original, &change.applied, out)?;
                }
            }
            Status::AlreadySet => writeln!(out, "  už je nastavené")?,
            Status::NotApplicable(reason) => writeln!(out, "  netýka sa: {reason}")?,
            Status::Unknown(reason) => {
                ok = false;
                writeln!(out, "  stav sa nedá zistiť: {reason}")?;
            }
        }
        write_left_out(&item.left_out, out)?;
    }
    Ok(ok)
}

fn set(
    system: &mut dyn System,
    settings: &[&Setting],
    folder: &Path,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let path = folder.join(format!("zora-zaznam-{seconds}.json"));
    let mut record = Record::default();
    let mut save = |record: &Record| record.save(&path);
    let results = apply(system, settings, &mut record, &mut save, &mut |_| {});
    let mut ok = true;
    for result in &results {
        title(result.setting, out)?;
        match &result.outcome {
            Outcome::Changed => {
                writeln!(out, "  zmenené a overené{}", restart(result.setting))?;
                let entry = record
                    .entries
                    .iter()
                    .find(|e| e.setting == result.setting.id);
                for change in entry.iter().flat_map(|entry| &entry.changes) {
                    write_change(change, &change.original, &change.applied, out)?;
                }
            }
            Outcome::AlreadySet => writeln!(out, "  už bolo nastavené")?,
            Outcome::NotApplicable(reason) => writeln!(out, "  netýka sa: {reason}")?,
            Outcome::Unknown(reason) => {
                ok = false;
                writeln!(out, "  nezmenené, stav sa nedá zistiť: {reason}")?;
            }
            Outcome::Failed { reason, restored } => {
                ok = false;
                let after = if *restored {
                    "všetko je ako predtým"
                } else {
                    "pôvodný stav sa nepodarilo úplne obnoviť, položka ostáva v zázname"
                };
                writeln!(out, "  nepodarilo sa: {reason}; {after}")?;
            }
        }
        write_left_out(&result.left_out, out)?;
    }
    if record.entries.is_empty() {
        writeln!(out, "Nič sa nezmenilo, vracať netreba nič.")?;
    } else {
        writeln!(out, "Záznam na vrátenie: {}", path.display())?;
    }
    Ok(ok)
}

fn show_undo(record: &Record, out: &mut dyn Write) -> io::Result<bool> {
    for entry in record.entries.iter().rev() {
        writeln!(out, "{}", entry.setting)?;
        for change in entry.changes.iter().rev() {
            write_change(change, &change.applied, &change.original, out)?;
        }
    }
    writeln!(out, "{ONLY_SHOWN}")?;
    Ok(true)
}

fn undo(
    system: &mut dyn System,
    catalog: &[Setting],
    record: &Record,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let mut ok = true;
    let results = revert(system, catalog, record, &mut |_| {});
    let changes = record
        .entries
        .iter()
        .rev()
        .flat_map(|entry| entry.changes.iter().rev());
    for (result, change) in results.iter().zip(changes) {
        writeln!(out, "{}", result.setting)?;
        match &result.outcome {
            RevertOutcome::Restored => {
                writeln!(out, "  vrátené a overené")?;
                write_change(change, &change.applied, &change.original, out)?;
            }
            RevertOutcome::AlreadyOriginal => writeln!(out, "  pôvodný stav už platil")?,
            RevertOutcome::ChangedByOther { now } => {
                ok = false;
                writeln!(out, "  medzitým to zmenil niekto iný, nechávam tak")?;
                write_change(change, &change.applied, now, out)?;
            }
            RevertOutcome::Rejected(reason) => {
                ok = false;
                writeln!(out, "  odmietnuté: {reason}")?;
            }
            RevertOutcome::Failed(reason) => {
                ok = false;
                writeln!(out, "  nepodarilo sa: {reason}")?;
            }
        }
    }
    Ok(ok)
}

fn title(setting: &Setting, out: &mut dyn Write) -> io::Result<()> {
    writeln!(out, "{} [{}]", setting.name, setting.id)
}

fn write_change(change: &Change, from: &State, to: &State, out: &mut dyn Write) -> io::Result<()> {
    for line in describe(&change.place, from, to) {
        writeln!(out, "    {line}")?;
    }
    Ok(())
}

fn write_left_out(reasons: &[String], out: &mut dyn Write) -> io::Result<()> {
    for reason in reasons {
        writeln!(out, "  časť sa vynechá: {reason}")?;
    }
    Ok(())
}

fn restart(setting: &Setting) -> &'static str {
    match setting.restart {
        Restart::None => "",
        Restart::Explorer => ", prejaví sa po novom spustení Prieskumníka",
        Restart::SignOut => ", prejaví sa po odhlásení a prihlásení",
        Restart::Computer => ", prejaví sa po reštarte počítača",
    }
}
