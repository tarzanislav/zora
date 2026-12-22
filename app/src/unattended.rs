//! Beh bez okna a bez otázok, na nastavenie viacerých počítačov. Čo sa stalo, povie návratový kód
//! a záznam.
//!
//! Program pozná iba dva tvary: `--bez-otazok <názov profilu>` a `--iba-ukaz <názov profilu>`.
//! Profil je údaj, ktorému sa neverí, rovnako ako výber z okna.

use std::ffi::OsString;
use std::process::ExitCode;
use std::time::Duration;

use zora_core::catalog::{Catalog, Scope, Setting};
use zora_core::choice::choose;
use zora_core::profile::Loaded;
use zora_helper::Session;

use crate::profiles::{Shelf, read};
use crate::program::Program;
use crate::run::{Host, Summary, refuse, set, show};
use crate::view::Kind;

/// Platí všetko, čo profil chce.
const DONE: u8 = 0;
/// Práca sa nezačala alebo sa nestihla dokončiť.
const NOT_STARTED: u8 = 1;
/// Platí iba časť.
const PARTLY: u8 = 2;
/// Nepodarilo sa nič.
const FAILED: u8 = 3;
/// Zlý profil alebo zlé zadanie.
const WRONG: u8 = 4;
/// Voľby počítača sa vynechali, lebo chýbali práva správcu.
const NO_RIGHTS: u8 = 5;
/// Počítač je hotový, voľby konta sa vynechali, lebo ZORA bežala s právami správcu.
const ONLY_COMPUTER: u8 = 6;

/// Po tomto čase program skončí, aj keby niektoré volanie Windows neodpovedalo. Otázku Windows, na
/// ktorú nikto neodpovie, zavrie Windows sám po dvoch minútach.
const LIMIT: Duration = Duration::from_secs(30 * 60);

/// Či má program bežať bez otázok. Pri akomkoľvek parametri: ani po preklepe sa nesmie otvoriť okno,
/// ktoré by na počítači bez človeka zablokovalo ďalšiu prácu.
pub fn wanted() -> bool {
    std::env::args_os().len() > 1
}

/// Celý beh; vráti kód, s ktorým má program skončiť.
pub fn run(program: &Program, catalog: &Catalog) -> ExitCode {
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT);
        std::process::exit(NOT_STARTED.into());
    });
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let elevated = program.is_elevated();
    let work = |session: Session<'_>, host: &Host<'_>| perform(session, host, &args, elevated);
    let code = program.unattended(catalog, work);
    ExitCode::from(code.unwrap_or(NOT_STARTED))
}

/// Prečíta zadanie a profil, vykoná ich a zapíše záznam.
pub fn perform(session: Session<'_>, host: &Host<'_>, args: &[OsString], elevated: bool) -> u8 {
    let (only_show, name, settings, host) = match prepare(host, args, elevated) {
        Ok(task) => task,
        Err(reason) => {
            refuse(host, &reason);
            return WRONG;
        }
    };
    let chosen: Vec<&Setting> = settings.iter().collect();
    if only_show {
        let skipped = session.account.as_ref().err().map(String::as_str);
        let summary = show(&chosen, &host, skipped);
        return judge(&summary, &host, elevated);
    }
    match set(session, &chosen, &host, &|_| {}) {
        Ok(summary) => judge(&summary, &host, elevated),
        Err(reason) => {
            refuse(&host, &format!("Profil „{name}“: {reason}"));
            NOT_STARTED
        }
    }
}

/// Či sa má iba ukazovať, názov profilu, vybrané voľby a beh s poznámkami do záznamu.
type Task<'a> = (bool, String, Vec<Setting>, Host<'a>);

fn prepare<'a>(host: &Host<'a>, args: &[OsString], elevated: bool) -> Result<Task<'a>, String> {
    let args: Vec<Option<&str>> = args.iter().map(|arg| arg.to_str()).collect();
    let (only_show, name) = match args[..] {
        [Some("--bez-otazok"), Some(name)] => (false, name),
        [Some("--iba-ukaz"), Some(name)] => (true, name),
        _ => {
            return Err(
                "Nerozumiem zadaniu. Použi --bez-otazok <názov profilu> alebo \
                 --iba-ukaz <názov profilu>."
                    .to_owned(),
            );
        }
    };
    let catalog = host.words.catalog;
    let in_profile = |problem| format!("Profil „{name}“: {problem}");
    let loaded = find(host, name, elevated).map_err(in_profile)?;
    let mut problems = host.problems.clone();
    problems.extend(loaded.left_out());
    let settings = choose(host.words.system, catalog, &loaded.profile.choices);
    let settings = settings.map_err(in_profile)?;
    if settings.is_empty() {
        return Err(in_profile("nie je v ňom žiadna známa voľba.".to_owned()));
    }
    let host = Host {
        intro: vec![format!("Bez otázok podľa profilu „{name}“")],
        problems,
        ..host.clone()
    };
    Ok((only_show, name.to_owned(), settings, host))
}

/// Profil vedľa programu, inak v profile konta. S právami správcu iba vedľa programu.
fn find(host: &Host<'_>, name: &str, elevated: bool) -> Result<Loaded, String> {
    let shelves = [Shelf::Program, Shelf::Account];
    for shelf in &shelves[..if elevated { 1 } else { 2 }] {
        if let Some(loaded) = read(host, *shelf, name, host.words.catalog)? {
            return Ok(loaded);
        }
    }
    Err(if elevated {
        "vedľa programu nie je.".to_owned()
    } else {
        "nie je vedľa programu ani v profile konta.".to_owned()
    })
}

/// Návratový kód podľa toho, čo po behu platí.
fn judge(summary: &Summary, host: &Host<'_>, elevated: bool) -> u8 {
    let missed = |kind| {
        matches!(
            kind,
            Kind::Failed | Kind::Skipped | Kind::Unknown | Kind::Change
        )
    };
    let in_computer = |id: &str| {
        let mut catalog = host.words.catalog.iter();
        catalog.any(|setting| setting.id == id && setting.scope == Scope::Computer)
    };
    let all = summary
        .rows
        .iter()
        .map(|row| (row.kind, in_computer(&row.id)));
    let (missed, fine): (Vec<_>, Vec<_>) = all.partition(|(kind, _)| missed(*kind));
    let skipped = |computer| missed.contains(&(Kind::Skipped, computer));
    let only_skipped = missed.iter().all(|(kind, _)| *kind == Kind::Skipped);
    if missed.is_empty() && host.problems.is_empty() {
        DONE
    } else if !elevated && only_skipped && skipped(true) {
        NO_RIGHTS
    } else if fine.is_empty() && !missed.iter().any(|(kind, _)| *kind == Kind::Change) {
        FAILED
    } else if elevated && only_skipped && !skipped(true) && host.problems.is_empty() {
        ONLY_COMPUTER
    } else {
        PARTLY
    }
}
