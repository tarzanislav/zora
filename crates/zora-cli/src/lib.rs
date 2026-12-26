//! Textový režim ZORY na spustenie bez okna, napríklad na mnohých počítačoch naraz.
//!
//! Zatiaľ ho používa iba vývojový program `zora-cli`. Neskôr ho spustí ten istý `Zora.exe`.

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use zora_core::catalog::Setting;
use zora_core::choice::{Choice, choose};
use zora_core::describe::{Words, takes_effect};
use zora_core::drive::{Drive, Form, Password, fill};
use zora_core::names::before_restart;
use zora_core::plan::{Status, current, plan};
use zora_core::programs::{Added, PREFIX, Program};
use zora_core::record::Change;
use zora_core::secret::Secret;
use zora_core::state::State;
use zora_core::system::System;
use zora_helper::Session;
use zora_helper::programs::{Place, only_files, resolve};
use zora_helper::protocol::{ProgramReport, ProgramResult, Reply, SetReport, UndoReport};
use zora_helper::supply::{Downloads, Shop, Step};

const HELP: &str = "\
Použitie: zora-cli <príkaz>

  ukaz [id…]                  ukáže dnešný stav a čo by sa zmenilo; nič nemení (predvolené)
  nastav <id…> [--naozaj]     nastaví vybrané voľby a uloží záznam na vrátenie
  vrat [--naozaj]             vráti zmeny posledného behu
  uzavri --naozaj             to isté, ale beh uzavrie, aj keď sa niečo vrátiť nedá
  odinstaluj [--naozaj]       odinštaluje programy, ktoré pridala ZORA

Voľba, ktorá potrebuje text, sa píše spolu s ním, napríklad pocitac.skupina=SKUPINA.
Sieťový disk: konto.sietovy-disk=<písmeno>:<cesta> --meno=<konto>, cesta je napríklad \\\\server\\adresar.
Heslo sa tu nepíše, program si ho vypýta.
Program na inštaláciu má označenie program.<názov>; pred ňou sa ZORA opýta v okienku.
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

/// Programy a kde sa hľadajú ich súbory.
pub struct Goods<'a> {
    /// Zoznam programov a čo je nainštalované.
    pub shop: Shop<'a>,
    /// Priečinok s programom ZORA.
    pub beside: Option<PathBuf>,
    /// Priečinok ZORY v profile konta, alebo prečo sa nedá zistiť. Treba ho iba na sťahovanie.
    pub data: Result<PathBuf, String>,
}

/// Vykoná príkaz a vráti, či sa všetko podarilo.
pub fn run(
    args: &[String],
    session: &mut Session<'_>,
    network: &mut Network<'_>,
    goods: &Goods<'_>,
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
        [] | ["ukaz"] if !really => {
            let programs = goods.shop.programs.iter().collect::<Vec<_>>();
            show(&words(session), catalog, out)
                .and_then(|ok| show_programs(goods, &programs, ok, out))
        }
        ["ukaz", ref ids @ ..] if !really => {
            let (programs, ids) = select_programs(goods, ids)?;
            let settings = select(session, &ids, user, true)?.0;
            show(&words(session), &settings, out)
                .and_then(|ok| show_programs(goods, &programs, ok, out))
        }
        ["nastav", ref ids @ ..] if !ids.is_empty() => {
            let (programs, ids) = select_programs(goods, ids)?;
            let (mut settings, form) = select(session, &ids, user, false)?;
            if really {
                sign_in(session, network, &mut settings, form)?;
                let settings: Vec<&Setting> = settings.iter().collect();
                set(session, &settings, goods, &programs, out)
            } else {
                show(&words(session), &settings, out)
                    .and_then(|ok| show_programs(goods, &programs, ok, out))
                    .and_then(|ok| writeln!(out, "{ONLY_SHOWN}").map(|()| ok))
            }
        }
        ["odinstaluj"] => {
            let added = goods.shop.inventory.added()?;
            uninstall(session, goods, &added, really, out)
        }
        ["vrat"] if really => undo(session, false, out),
        ["uzavri"] if really => undo(session, true, out),
        ["vrat"] => show_undo(session, out),
        _ => return Err(HELP.to_owned()),
    };
    done.map_err(|error| format!("Výpis sa nepodaril: {error}"))
}

/// Oddelí programy od volieb. Neznámy alebo opakovaný program je chyba.
fn select_programs<'a, 'b>(
    goods: &Goods<'a>,
    ids: &[&'b str],
) -> Result<(Vec<&'a Program>, Vec<&'b str>), String> {
    let (wanted, others): (Vec<&str>, Vec<&str>) =
        ids.iter().partition(|id| id.starts_with(PREFIX));
    let mut programs: Vec<&Program> = Vec::new();
    for id in wanted {
        let program = goods.shop.programs.iter().find(|program| program.id == id);
        let program = program.filter(|program| programs.iter().all(|other| other.id != program.id));
        programs
            .push(program.ok_or_else(|| format!("Program {id} ZORA nepozná alebo je dvakrát"))?);
    }
    Ok((programs, others))
}

fn show_programs(
    goods: &Goods<'_>,
    programs: &[&Program],
    ok: bool,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let mut ok = ok;
    for program in programs {
        writeln!(out, "{} [{}]", program.title(), program.id)?;
        match goods.shop.judge(program) {
            None => writeln!(out, "  nainštaluje sa, {}", program.megabytes())?,
            Some(report) => ok &= write_program(Some(program), &report, out)?,
        }
    }
    Ok(ok)
}

/// Povie, ako program dopadol, a vráti, či dobre.
fn write_program(
    program: Option<&Program>,
    report: &ProgramReport,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let restart = |restart: &bool| if *restart { ", treba reštart" } else { "" };
    let (text, ok) = match report {
        ProgramReport::Installed {
            version,
            restart: need,
        } => {
            let text = format!("nainštalovaný a overený, verzia {version}{}", restart(need));
            (text, true)
        }
        ProgramReport::Present(version) => {
            let text = program.map(|program| program.describe_present(version.as_deref()));
            (text.unwrap_or_default(), true)
        }
        ProgramReport::Removed { restart: need } => {
            (format!("odinštalovaný{}", restart(need)), true)
        }
        ProgramReport::Gone => ("medzi nainštalovanými už nebol".to_owned(), true),
        ProgramReport::Failed(reason) => (format!("nepodarilo sa: {reason}"), false),
        ProgramReport::Skipped(reason) => (format!("vynechané: {reason}"), false),
    };
    writeln!(out, "  {text}")?;
    Ok(ok)
}

fn uninstall(
    session: &mut Session<'_>,
    goods: &Goods<'_>,
    added: &[(String, Added)],
    really: bool,
    out: &mut dyn Write,
) -> io::Result<bool> {
    let ids: Vec<String> = added.iter().map(|(id, _)| id.clone()).collect();
    if ids.is_empty() || !really {
        for (id, added) in added {
            let there = match resolve(goods.shop.inventory, added) {
                Ok(Place::Listed(_)) => "odinštaluje sa".to_owned(),
                Ok(Place::Files) => only_files(added),
                Ok(Place::Gone) => "medzi nainštalovanými už nie je".to_owned(),
                Err(_) => "nedá sa zistiť, či ešte je nainštalovaný".to_owned(),
            };
            writeln!(out, "{} {} [{id}]\n  {there}", added.name, added.version)?;
        }
        writeln!(out, "{ONLY_SHOWN}")?;
        return Ok(true);
    }
    let mut results = Vec::new();
    session.uninstall(&ids, &mut |reply| {
        if let Reply::Program(result) = reply {
            results.push(result.clone());
        }
    });
    let mut ok = true;
    for ProgramResult { program, report } in &results {
        writeln!(out, "{program}")?;
        ok &= write_program(None, report, out)?;
    }
    Ok(ok)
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

fn set(
    session: &mut Session<'_>,
    settings: &[&Setting],
    goods: &Goods<'_>,
    programs: &[&Program],
    out: &mut dyn Write,
) -> io::Result<bool> {
    let mut ok = true;
    let mut changed = false;
    let mut done = Vec::new();
    let downloads = goods.data.as_deref().map(Downloads::new);
    let mut supply = |note: &mut dyn FnMut(&Reply)| {
        let mut step = |program: &Program, step| {
            if let Step::Done(report) = step {
                let program = program.id.clone();
                note(&Reply::Program(ProgramResult { program, report }));
            }
        };
        let downloads = match &downloads {
            Ok(downloads) => downloads,
            Err(reason) => {
                for program in programs {
                    step(
                        program,
                        Step::Done(ProgramReport::Failed(reason.to_string())),
                    );
                }
                return Vec::new();
            }
        };
        let (beside, stop) = (goods.beside.as_deref(), AtomicBool::new(false));
        goods
            .shop
            .prepare(programs, beside, downloads, &stop, &mut step)
    };
    let results = session.set(settings, &mut supply, &mut |reply| {
        if let Reply::Program(result) = reply {
            done.push(result.clone());
        }
    });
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
    for program in programs {
        writeln!(out, "{} [{}]", program.title(), program.id)?;
        for result in done.iter().filter(|result| result.program == program.id) {
            ok &= write_program(Some(program), &result.report, out)?;
        }
    }
    if changed {
        writeln!(out, "Zmeny vráti príkaz „vrat“.")?;
    } else if !settings.is_empty() {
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
