//! Textový režim ZORY na spustenie bez okna, napríklad na mnohých počítačoch naraz.
//!
//! Zatiaľ ho používa iba vývojový program `zora-cli`. Neskôr ho spustí ten istý `Zora.exe`.

use std::io::{self, Write};

use zora_core::catalog::Setting;
use zora_core::describe::{Words, takes_effect};
use zora_core::plan::{Status, plan};
use zora_core::record::Change;
use zora_core::state::State;
use zora_helper::Session;
use zora_helper::protocol::{SetReport, UndoReport};

const HELP: &str = "\
Použitie: zora-cli <príkaz>

  ukaz [id…]                  ukáže dnešný stav a čo by sa zmenilo; nič nemení (predvolené)
  nastav <id…> [--naozaj]     nastaví vybrané voľby a uloží záznam na vrátenie
  vrat [--naozaj]             vráti zmeny posledného behu

Bez --naozaj sa iba ukáže, čo by sa stalo.";

const REALLY: &str = "--naozaj";
const ONLY_SHOWN: &str = "Nič sa nezmenilo. Ak to chceš naozaj vykonať, pridaj --naozaj.";

/// Vykoná príkaz a vráti, či sa všetko podarilo.
pub fn run(
    args: &[String],
    session: &mut Session<'_>,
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
    let catalog = session.catalog;
    let done = match args[..] {
        [] | ["ukaz"] if !really => show(&words(session), catalog, out),
        ["ukaz", ref ids @ ..] if !really => show(&words(session), select(catalog, ids)?, out),
        ["nastav", ref ids @ ..] if !ids.is_empty() => {
            let settings = select(catalog, ids)?;
            if really {
                set(session, &settings, out)
            } else {
                show(&words(session), settings, out)
                    .and_then(|ok| writeln!(out, "{ONLY_SHOWN}").map(|()| ok))
            }
        }
        ["vrat"] if really => undo(session, out),
        ["vrat"] => show_undo(session, out),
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

fn words<'a>(session: &'a Session<'_>) -> Words<'a> {
    Words {
        catalog: session.catalog,
        system: &*session.system,
    }
}

fn show<'a>(
    words: &Words<'_>,
    settings: impl IntoIterator<Item = &'a Setting>,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let mut ok = true;
    for item in plan(words.system, settings) {
        title(item.setting, out)?;
        match &item.status {
            Status::Change(changes) => {
                writeln!(out, "  zmení sa{}", restart(item.setting))?;
                for change in changes {
                    write_change(words, change, &change.original, &change.applied, out)?;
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

fn set(session: &mut Session<'_>, settings: &[&Setting], out: &mut dyn Write) -> io::Result<bool> {
    let mut ok = true;
    let mut changed = false;
    let results = session.set(settings, &mut |_| {});
    for (setting, result) in settings.iter().zip(&results) {
        title(setting, out)?;
        match &result.report {
            SetReport::Changed(changes) => {
                changed = true;
                writeln!(out, "  zmenené a overené{}", restart(setting))?;
                for change in changes {
                    write_change(
                        &words(session),
                        change,
                        &change.original,
                        &change.applied,
                        out,
                    )?;
                }
            }
            SetReport::AlreadySet => writeln!(out, "  už bolo nastavené")?,
            SetReport::NotApplicable(reason) => writeln!(out, "  netýka sa: {reason}")?,
            SetReport::Unknown(reason) => {
                ok = false;
                writeln!(out, "  nezmenené, stav sa nedá zistiť: {reason}")?;
            }
            SetReport::Failed { reason, restored } => {
                ok = false;
                changed |= !restored;
                let after = if *restored {
                    "všetko je ako predtým"
                } else {
                    "pôvodný stav nemusí byť úplne obnovený, položka ostáva v zázname"
                };
                writeln!(out, "  nepodarilo sa: {reason}; {after}")?;
            }
            SetReport::Skipped(reason) => {
                ok = false;
                writeln!(out, "  vynechané: {reason}")?;
            }
        }
        write_left_out(&result.left_out, out)?;
    }
    if changed {
        writeln!(out, "Zmeny vráti príkaz „vrat“.")?;
    } else {
        writeln!(out, "Nič sa nezmenilo, vracať netreba nič.")?;
    }
    Ok(ok)
}

fn show_undo(session: &Session<'_>, out: &mut dyn Write) -> io::Result<bool> {
    let last = session.last();
    for entry in last
        .records()
        .flat_map(|record| record.entries.iter().rev())
    {
        writeln!(out, "{}", entry.setting)?;
        for change in entry.changes.iter().rev() {
            write_change(
                &words(session),
                change,
                &change.applied,
                &change.original,
                out,
            )?;
        }
    }
    write_problems(&last.problems, out)?;
    writeln!(out, "{ONLY_SHOWN}")?;
    Ok(last.problems.is_empty())
}

fn undo(session: &mut Session<'_>, out: &mut dyn Write) -> io::Result<bool> {
    let undone = session.undo(&mut |_| {});
    let mut ok = undone.problems.is_empty();
    for result in &undone.results {
        let change = &result.change;
        writeln!(out, "{}", result.setting)?;
        match &result.report {
            UndoReport::Restored => {
                writeln!(out, "  vrátené a overené")?;
                write_change(
                    &words(session),
                    change,
                    &change.applied,
                    &change.original,
                    out,
                )?;
            }
            UndoReport::AlreadyOriginal => writeln!(out, "  pôvodný stav už platil")?,
            UndoReport::ChangedByOther(now) => {
                ok = false;
                writeln!(out, "  medzitým to zmenil niekto iný, nechávam tak")?;
                write_change(&words(session), change, &change.applied, now, out)?;
            }
            UndoReport::Rejected(reason) => {
                ok = false;
                writeln!(out, "  odmietnuté: {reason}")?;
            }
            UndoReport::Failed(reason) => {
                ok = false;
                writeln!(out, "  nepodarilo sa: {reason}")?;
            }
        }
    }
    if undone.results.is_empty() {
        writeln!(out, "Nič sa nevrátilo.")?;
    }
    write_problems(&undone.problems, out)?;
    Ok(ok)
}

fn write_problems(problems: &[String], out: &mut dyn Write) -> io::Result<()> {
    for problem in problems {
        writeln!(out, "Časť sa nedá vrátiť: {problem}")?;
    }
    Ok(())
}

fn title(setting: &Setting, out: &mut dyn Write) -> io::Result<()> {
    writeln!(out, "{} [{}]", setting.name, setting.id)
}

fn write_change(
    words: &Words<'_>,
    change: &Change,
    from: &State,
    to: &State,
    out: &mut dyn Write,
) -> io::Result<()> {
    for line in words.describe(&change.place, from, to) {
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

fn restart(setting: &Setting) -> String {
    takes_effect(setting.restart)
        .map(|when| format!(", prejaví sa {when}"))
        .unwrap_or_default()
}
