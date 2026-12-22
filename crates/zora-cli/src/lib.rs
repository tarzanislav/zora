//! Textový režim ZORY na spustenie bez okna, napríklad na mnohých počítačoch naraz.
//!
//! Zatiaľ ho používa iba vývojový program `zora-cli`. Neskôr ho spustí ten istý `Zora.exe`.

use std::io::{self, Write};

use zora_core::catalog::Setting;
use zora_core::choice::{Choice, choose};
use zora_core::describe::{Words, takes_effect};
use zora_core::drive::{Drive, Form, Password, fill};
use zora_core::names::before_restart;
use zora_core::plan::{Status, current, plan};
use zora_core::record::Change;
use zora_core::secret::Secret;
use zora_core::state::State;
use zora_core::system::System;
use zora_helper::Session;
use zora_helper::protocol::{SetReport, UndoReport};

const HELP: &str = "\
Použitie: zora-cli <príkaz>

  ukaz [id…]                  ukáže dnešný stav a čo by sa zmenilo; nič nemení (predvolené)
  nastav <id…> [--naozaj]     nastaví vybrané voľby a uloží záznam na vrátenie
  vrat [--naozaj]             vráti zmeny posledného behu
  uzavri --naozaj             to isté, ale beh uzavrie, aj keď sa niečo vrátiť nedá

Voľba, ktorá potrebuje text, sa píše spolu s ním, napríklad pocitac.skupina=SKUPINA.
Sieťový disk: konto.sietovy-disk=<písmeno>:<cesta> --meno=<konto>, cesta je napríklad \\\\server\\adresar.
Heslo sa tu nepíše, program si ho vypýta.
Bez --naozaj sa iba ukáže, čo by sa stalo.";

const REALLY: &str = "--naozaj";
const ONLY_SHOWN: &str = "Nič sa nezmenilo. Ak to chceš naozaj vykonať, pridaj --naozaj.";

const USER: &str = "--meno=";

/// Čím sa pripojí sieťový disk.
pub struct Network<'a> {
    /// Vypýta heslo od človeka. Z príkazového riadka by ho videli aj iné programy.
    pub ask: &'a mut dyn FnMut() -> Result<Secret, String>,
    /// Počítač, ktorý disk pripojí týmto heslom.
    pub connect: fn(Drive, Secret) -> Box<dyn System>,
}

/// Vykoná príkaz a vráti, či sa všetko podarilo.
pub fn run(
    args: &[String],
    session: &mut Session<'_>,
    network: &mut Network<'_>,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let really = args.iter().any(|arg| arg == REALLY);
    let user = args.iter().find_map(|arg| arg.strip_prefix(USER));
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != REALLY && !arg.starts_with(USER))
        .collect();
    if let Some(unknown) = args.iter().find(|arg| arg.starts_with('-')) {
        return Err(format!("Neznámy prepínač {unknown}\n\n{HELP}"));
    }
    let catalog = session.catalog;
    let done = match args[..] {
        [] | ["ukaz"] if !really => show(&words(session), catalog, out),
        ["ukaz", ref ids @ ..] if !really => {
            let settings = select(session, ids, user, true)?.0;
            show(&words(session), &settings, out)
        }
        ["nastav", ref ids @ ..] if !ids.is_empty() => {
            let (mut settings, form) = select(session, ids, user, false)?;
            if really {
                sign_in(session, network, &mut settings, form)?;
                set(session, &settings.iter().collect::<Vec<_>>(), out)
            } else {
                show(&words(session), &settings, out)
                    .and_then(|ok| writeln!(out, "{ONLY_SHOWN}").map(|()| ok))
            }
        }
        ["vrat"] if really => undo(session, false, out),
        ["uzavri"] if really => undo(session, true, out),
        ["vrat"] => show_undo(session, out),
        _ => return Err(HELP.to_owned()),
    };
    done.map_err(|error| format!("Výpis sa nepodaril: {error}"))
}

/// Nájde voľby podľa označení, prípadne aj s textom za rovnítkom. Pri chybe sa nevykoná nič.
/// `look` dovolí text vynechať: ukázať sa dá aj dnešný stav. Vráti aj údaje pre sieťový disk; voľba
/// je nimi vyplnená, akoby heslo už bolo zadané.
fn select(
    session: &Session<'_>,
    args: &[&str],
    user: Option<&str>,
    look: bool,
) -> Result<(Vec<Setting>, Option<Form>), String> {
    let find = |arg: &&str| session.catalog.iter().find(|s| s.id == *arg).cloned();
    if let (true, Some(settings)) = (look, args.iter().map(find).collect()) {
        return Ok((settings, None));
    }
    let is_drive = |id: &str| {
        let mut catalog = session.catalog.iter();
        catalog.any(|setting| setting.id == id && setting.drive_example().is_some())
    };
    let mut form = None;
    let choices = args.iter().map(|arg| {
        let (id, text) = arg
            .split_once('=')
            .map_or((*arg, None), |(id, text)| (id, Some(text)));
        let text = text.filter(|text| {
            let drive = is_drive(id);
            if let (true, Some((letter, path))) = (drive, text.split_once(':')) {
                form = Some(Form {
                    letter: letter.to_owned(),
                    path: path.to_owned(),
                    user: user.unwrap_or_default().to_owned(),
                    password: user.map_or(Password::Missing, |_| Password::Typed),
                });
            }
            !drive
        });
        Choice {
            id: id.to_owned(),
            text: text.map(ToOwned::to_owned),
        }
    });
    let choices: Vec<Choice> = choices.collect();
    let mut settings = choose(&*session.system, session.catalog, &choices)?;
    for setting in settings.iter_mut().filter(|s| s.drive_example().is_some()) {
        let form = form.as_ref().ok_or("Napíš písmeno a cestu.")?;
        let drive = form.check(&*session.system);
        *setting = setting.with_drive(&drive.map_err(|problem| problem.text)?);
    }
    Ok((settings, form))
}

/// Vypýta heslo, ak treba, a pripraví pripojenie sieťového disku.
fn sign_in(
    session: &mut Session<'_>,
    network: &mut Network<'_>,
    settings: &mut [Setting],
    form: Option<Form>,
) -> Result<(), String> {
    let Some(mut form) = form else {
        return Ok(());
    };
    let secret = match form.password {
        Password::Typed => (network.ask)()?,
        _ => Secret::new("")?,
    };
    if form.password == Password::Typed && secret.is_empty() {
        form.password = Password::Empty;
    }
    if let Some(drive) = fill(&*session.system, settings, Some(&form), &secret)? {
        session.system = (network.connect)(drive, secret);
    }
    Ok(())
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
            Status::AlreadySet if item.setting.is_blank() => {
                writeln!(out, "  nemení sa, nie je vyplnená")?;
                for (place, state) in current(words.system, item.setting) {
                    for (name, value) in words.values(&place, &state) {
                        writeln!(out, "    {name}: {value}")?;
                    }
                }
            }
            Status::AlreadySet => writeln!(out, "  už je nastavené")?,
            Status::NotApplicable(reason) => writeln!(out, "  netýka sa: {reason}")?,
            Status::Unknown(reason) => {
                ok = false;
                writeln!(out, "  stav sa nedá zistiť: {reason}")?;
            }
        }
        if let Some(note) = item.setting.drive().and_then(Drive::note) {
            writeln!(out, "  pozor: {note}")?;
        }
        write_waiting(words.system, item.setting, out)?;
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
        write_waiting(&*session.system, setting, out)?;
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

fn undo(session: &mut Session<'_>, close: bool, out: &mut dyn Write) -> io::Result<bool> {
    let undone = session.undo(close, &mut |_| {});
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
            UndoReport::NotStarted(reason) => {
                ok = false;
                writeln!(
                    out,
                    "  spôsob spúšťania vrátený, ale služba sa nespustila: {reason}"
                )?;
            }
            UndoReport::AlreadyOriginal => writeln!(out, "  pôvodný stav už platil")?,
            UndoReport::ChangedByOther(now) => {
                ok = false;
                writeln!(out, "  medzitým to zmenil niekto iný, nechávam tak")?;
                write_change(&words(session), change, &change.applied, now, out)?;
            }
            UndoReport::Absent(reason) => writeln!(out, "  nevracia sa: {reason}")?,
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
    if !close && undone.results.iter().any(|r| !r.report.is_settled()) {
        writeln!(
            out,
            "Skoršie behy vráti ZORA až po ňom; uzavrie ho príkaz „uzavri“."
        )?;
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

/// Povie, že počítač ešte beží pod starým názvom.
fn write_waiting(system: &dyn System, setting: &Setting, out: &mut dyn Write) -> io::Result<()> {
    if let Some(name) = before_restart(system, setting) {
        writeln!(out, "  čaká na reštart, zatiaľ platí {name}")?;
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
