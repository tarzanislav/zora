//! Beh bez okna a bez otázok, na nastavenie viacerých počítačov. Čo sa stalo, povie návratový kód
//! a záznam. S právami správcu program nezapisuje do žiadneho priečinka, kam môže bežné konto, a preto
//! namiesto záznamu uloží krátky výsledok do registra.
//!
//! Program pozná iba dva tvary: `--bez-otazok <názov profilu>` a `--iba-ukaz <názov profilu>`.
//! Tretí tvar, `--sprava`, patrí k [`crate::report`].
//! Profil je údaj, ktorému sa neverí, rovnako ako výber z okna.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use zora_core::catalog::{Catalog, Scope, Setting};
use zora_core::choice::choose;
use zora_core::profile::{Loaded, check_name};
use zora_core::programs::PREFIX;
use zora_core::startup::{Item, find};
use zora_helper::Session;

use crate::comparison::View;
use crate::diary;
use crate::log::Hidden;
use crate::profiles::{Shelf, is_unique, read};
use crate::program::Program;
use crate::run::{Host, Summary, hidden, refuse, set, show, typed};
use crate::site;
use crate::view::Kind;
use crate::watch;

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

/// Voľba, ktorá si pýta heslo. Bez človeka sa vynechá, aj keby ju katalóg poznal.
const DRIVE: &str = "konto.sietovy-disk";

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
        diary::trouble("behu", "neskončil do 30 minút, program sa ukončuje");
        std::process::exit(NOT_STARTED.into());
    });
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let elevated = program.is_elevated();
    if elevated {
        program.save_last_run("Beh bez otázok sa začal a ešte neskončil.");
    }
    let done = program.unattended(catalog, |session, host| {
        // S právami správcu sa do súborov konta nezapisuje, `host` vtedy priečinok nemá. Ani WebView2 sa
        // vtedy nehľadá, jeho miesto vie určiť konto.
        if host.data.is_some() {
            let profile = args.get(1).and_then(|name| name.to_str());
            let site = site::Site::new(program);
            diary::begin(host, "beh bez otázok", &site, profile.unwrap_or_default());
            watch::report();
        }
        let done = perform(session, host, &args, elevated);
        diary::note(&format!("návratový kód {}", done.0));
        diary::end();
        done
    });
    let Ok((code, result)) = done else {
        return ExitCode::from(NOT_STARTED);
    };
    if elevated {
        program.save_last_run(&result);
    }
    ExitCode::from(code)
}

/// Prečíta zadanie a profil a vykoná ich. Vráti kód a krátky výsledok slovami.
pub fn perform(
    session: Session<'_>,
    host: &Host<'_>,
    args: &[OsString],
    elevated: bool,
) -> (u8, String) {
    let refused = |host: &Host<'_>, code, reason: &str| {
        refuse(host, reason);
        let hidden = hidden(host, std::iter::empty());
        let lines = ["Práca sa nezačala".to_owned(), hidden.clean(reason)];
        (code, result(host, code, &lines, &hidden))
    };
    let (only_show, settings, host) = match prepare(host, args) {
        Ok(task) => task,
        Err(reason) => return refused(host, WRONG, &reason),
    };
    let chosen: Vec<&Setting> = settings.iter().collect();
    // Ešte pred behom, potom by pôvodný názov počítača už nebolo odkiaľ zistiť.
    let hidden = hidden(&host, typed(&chosen));
    let texts = chosen.iter().filter_map(|setting| setting.text());
    let texts: Vec<String> = texts.map(|(_, text)| text.to_owned()).collect();
    let _typing = diary::Typing::new(&texts);
    let summary = if only_show {
        let skipped = session.account.as_ref().err().map(String::as_str);
        show(&chosen, &host, skipped)
    } else {
        match set(
            session,
            &chosen,
            &[],
            &[],
            &host,
            &AtomicBool::new(false),
            &|message| diary::progress(&message),
        ) {
            Ok(summary) => summary,
            Err(reason) => return refused(&host, NOT_STARTED, &reason),
        }
    };
    diary::finished(&summary);
    let code = judge(&summary, &host, elevated);
    let mut lines = vec![summary.title.to_owned()];
    // Slová programu sa nečistia: skupina „volieb“ by v nich svojou značkou prezradila samu seba.
    lines.extend(summary.lines.iter().map(|line| {
        if line.starts_with("Pozor: ") {
            hidden.clean(line)
        } else {
            line.clone()
        }
    }));
    lines.extend(summary.comparison.iter().flat_map(View::short));
    lines.extend(missed(&summary, &hidden));
    (code, result(&host, code, &lines, &hidden))
}

/// Krátky výsledok pre toho, kto beh spustil: kedy, kód a riadky, v ktorých už mená nie sú.
fn result(host: &Host<'_>, code: u8, lines: &[String], hidden: &Hidden) -> String {
    let [year, month, day, hour, minute, _] = host.now;
    let version = env!("CARGO_PKG_VERSION");
    let mut text = format!("ZORA {version}, {day}. {month}. {year} {hour}:{minute:02}, kód {code}");
    let intro = host.intro.iter().map(|line| hidden.clean(line));
    for line in intro.chain(lines.iter().cloned()) {
        text.push_str("\r\n");
        text.push_str(&line);
    }
    text
}

/// Čo sa nepodarilo a prečo; voľby s rovnakým dôvodom sú spolu.
fn missed(summary: &Summary, hidden: &Hidden) -> Vec<String> {
    let mut reasons: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    for row in summary.rows.iter().filter(|row| is_missed(row.kind)) {
        let reason = row.reason.as_deref().unwrap_or_default();
        reasons
            .entry((row.label, reason))
            .or_default()
            // V označení programu po štarte je jeho názov a v tom môže byť meno konta.
            .push(match Item::parse(&row.id) {
                Some(_) => hidden.clean(&row.id),
                None => row.id.clone(),
            });
    }
    let line = |((label, reason), ids): ((&str, &str), Vec<String>)| {
        let reason = if reason.is_empty() {
            String::new()
        } else {
            format!(" – {}", hidden.clean(reason))
        };
        format!("{label}{reason}: {}", ids.join(", "))
    };
    reasons.into_iter().map(line).collect()
}

/// Či sa má iba ukazovať, vybrané voľby a beh s poznámkami do záznamu.
type Task<'a> = (bool, Vec<Setting>, Host<'a>);

fn prepare<'a>(host: &Host<'a>, args: &[OsString]) -> Result<Task<'a>, String> {
    let args: Vec<Option<&str>> = args.iter().map(|arg| arg.to_str()).collect();
    let (only_show, name) = match args[..] {
        [Some("--bez-otazok"), Some(name)] => (false, name),
        [Some("--iba-ukaz"), Some(name)] => (true, name),
        _ => {
            return Err("Nerozumiem zadaniu. Použi --bez-otazok <názov profilu>, \
                 --iba-ukaz <názov profilu> alebo --sprava."
                .to_owned());
        }
    };
    check_name(name)?;
    let catalog = host.words.catalog;
    let in_profile = |problem: &str| format!("Profil „{name}“: {problem}");
    let loaded = read(host, Shelf::Program, name, catalog);
    let loaded = loaded.map_err(|problem| in_profile(&problem))?;
    let mut loaded = loaded.ok_or_else(|| in_profile("vedľa programu nie je."))?;
    let mut problems = leave_out(name, &mut loaded, catalog);
    let settings = choose(host.words.system, catalog, &loaded.profile.choices);
    let settings = settings.map_err(|problem| in_profile(&problem))?;
    if settings.is_empty() {
        problems.push("V profile nie je nič, čo by sa dalo nastaviť.".to_owned());
        return Err(in_profile(&problems.join(" ")));
    }
    let host = Host {
        intro: vec![format!("Bez otázok podľa profilu „{name}“")],
        problems,
        ..host.clone()
    };
    Ok((only_show, settings, host))
}

/// Vynechá, čo sa bez človeka nastaviť nemá alebo táto verzia nepozná, a povie prečo.
fn leave_out(name: &str, loaded: &mut Loaded, catalog: &[Setting]) -> Vec<String> {
    let mut problems = Vec::new();
    let choices = &mut loaded.profile.choices;
    let before = choices.len() + loaded.unknown.len();
    choices.retain(|choice| choice.id != DRIVE);
    loaded.unknown.retain(|(_, id)| id != DRIVE);
    if choices.len() + loaded.unknown.len() < before {
        problems.push(
            "Sieťový disk sa bez otázok nepripája, heslo k nemu v profile nikdy nie je. Pripoj ho \
             v okne."
                .to_owned(),
        );
    }
    let before = choices.len();
    choices.retain(|choice| !choice.id.starts_with(PREFIX));
    if choices.len() < before {
        problems.push(
            "Programy sa bez otázok neinštalujú, ich zoznam musí niekto potvrdiť. Nainštaluj ich \
             v okne."
                .to_owned(),
        );
    }
    let before = choices.len();
    choices.retain(|choice| !choice.id.starts_with(zora_core::apps::PREFIX));
    if choices.len() < before {
        problems.push(
            "Aplikácie sa bez otázok neodoberajú, zmazanie ich údajov musí niekto potvrdiť. Odober ich \
             v okne."
                .to_owned(),
        );
    }
    let before = choices.len();
    let own = |text: &str| text.to_lowercase() == name.to_lowercase();
    choices.retain(|choice| !is_unique(choice, catalog) || choice.text.as_deref().is_some_and(own));
    if choices.len() < before {
        problems.push(
            "Názov počítača sa nenastaví, inak by ho mohlo dostať viac počítačov. Bez otázok sa \
             berie iba z profilu, ktorý sa volá rovnako ako počítač."
                .to_owned(),
        );
    }
    problems.extend(loaded.left_out());
    problems
}

/// Či po behu neplatí, čo profil chcel.
fn is_missed(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Failed | Kind::Skipped | Kind::Unknown | Kind::Change
    )
}

/// Návratový kód podľa toho, čo po behu platí.
fn judge(summary: &Summary, host: &Host<'_>, elevated: bool) -> u8 {
    let in_computer = |id: &str| {
        let setting = find(host.words.catalog, id);
        setting.is_some_and(|setting| setting.scope == Scope::Computer)
    };
    let all = summary
        .rows
        .iter()
        .map(|row| (row.kind, in_computer(&row.id)));
    let (missed, fine): (Vec<_>, Vec<_>) = all.partition(|(kind, _)| is_missed(*kind));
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
