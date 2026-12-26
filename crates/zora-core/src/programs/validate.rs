//! Overenie zoznamu programov. Chyba v ňom by sa spustila s právami správcu, preto sa tu stráži aj
//! to, čo by si inak bolo treba iba pamätať.

use std::collections::HashSet;

use super::installed::{numbers, package_code};
use super::{Kind, PREFIX, Program, Programs, TARGET, latest};
use crate::catalog::{Problem, check_text, is_valid_id};

const MAX_NAME: usize = 80;
const MAX_TEXT: usize = 800;
/// Najväčší inštalátor. Horná hranica odhalí preklep.
const MAX_SIZE: u64 = 1 << 30;
const MAX_MINUTES: u32 = 60;
/// Najviac megabajtov na disku; tiež proti preklepu.
const MAX_DISK: u32 = 10_000;

/// S čím sa musia začínať tiché parametre Inno Setup: bez otázok a bez reštartu.
const INNO: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART";
/// Čo musí pri Inno Setup dostať inštalácia navyše: pre všetky kontá, a keď treba reštart, má to
/// povedať kódom.
const INNO_INSTALL: [&str; 2] = ["/ALLUSERS", "/RESTARTEXITCODE=3010"];

pub(super) fn validate(file: &str, list: &Programs) -> Vec<Problem> {
    let mut problems = Vec::new();
    let (mut ids, mut names, mut folders) = (HashSet::new(), HashSet::new(), HashSet::new());
    let (mut sections, mut section) = (HashSet::new(), None);
    for program in &list.programs {
        let mut messages = Vec::new();
        if section.replace(&program.section) != Some(&program.section)
            && !sections.insert(&program.section)
        {
            messages.push("programy jednej časti majú byť za sebou".to_owned());
        }
        for (new, what) in [
            (ids.insert(program.id.clone()), "označenie"),
            (names.insert(program.name.to_lowercase()), "názov"),
            (folders.insert(program.folder.to_lowercase()), "priečinok"),
        ] {
            if !new {
                messages.push(format!("{what} už má iný program"));
            }
        }
        check(program, &mut messages);
        problems.extend(messages.into_iter().map(|message| Problem {
            file: file.to_owned(),
            setting: Some(program.id.clone()),
            line: None,
            message,
        }));
    }
    if list.number == 0 {
        problems.push(Problem {
            file: file.to_owned(),
            setting: None,
            line: None,
            message: "číslo zoznamu sa začína jednotkou".to_owned(),
        });
    }
    problems
}

fn check(program: &Program, out: &mut Vec<String>) {
    for (what, text, max) in [
        ("názov", &program.name, MAX_NAME),
        ("časť zoznamu", &program.section, MAX_NAME),
        ("vydavateľ", &program.publisher, MAX_NAME),
        ("licencia", &program.license, MAX_TEXT),
        ("popis", &program.description, MAX_TEXT),
        ("vedľajší účinok", &program.side_effect, MAX_TEXT),
        (
            "názov medzi nainštalovanými",
            &program.installed.name,
            MAX_NAME,
        ),
    ] {
        check_text(what, text, max, out);
    }
    if let Some(signer) = &program.signer {
        check_text("meno v podpise", signer, MAX_NAME, out);
    }
    if let Some(latest) = &program.latest {
        check_text("názov výrobku", &latest.product, MAX_NAME, out);
        check_text("výrobca", &latest.manufacturer, MAX_NAME, out);
    }
    let key = program.installed.key.as_deref();
    let mut require = |ok: bool, message: &str| {
        if !ok {
            out.push(message.to_owned());
        }
    };
    require(
        program.id.starts_with(PREFIX) && is_valid_id(&program.id),
        "označenie má mať tvar program.nazov",
    );
    require(
        key.is_none_or(|key| !key.is_empty() && key.len() < 256 && !key.contains('\\')),
        "kľúč medzi nainštalovanými nemá správny tvar",
    );
    let upgrade_code = program.installed.upgrade_code.as_deref();
    require(
        match program.kind {
            // Bez odtlačku sa kód jednej verzie pozná až zo súboru.
            Kind::Msi => [
                key.or(program.latest.as_ref().and(upgrade_code)),
                upgrade_code,
            ]
            .iter()
            .all(|code| code.and_then(package_code).is_some()),
            _ => upgrade_code.is_none(),
        },
        "balík MSI má mať v kľúči svoj kód a pri ňom kód spoločný pre všetky verzie, iný program nie",
    );
    let version = numbers(&program.version).filter(|numbers| !numbers.is_empty());
    require(
        version.is_some() && program.version.len() < 32,
        "verzia má byť z čísel oddelených bodkami",
    );
    require(is_address(&program.website), "stránka nie je adresa https");
    require(
        is_address(&program.url),
        "adresa súboru nie je adresa https",
    );
    require(
        (1..=MAX_SIZE).contains(&program.size),
        "dĺžka súboru je mimo rozsahu",
    );
    require(
        (1..=MAX_DISK).contains(&program.disk),
        "miesto na disku je mimo rozsahu",
    );
    match (&program.sha256, &program.latest) {
        (Some(hash), None) => require(
            hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "odtlačok má mať 64 malých šestnástkových číslic",
        ),
        (None, Some(rules)) => {
            require(
                is_address(&rules.url_arm64) && (1..=MAX_SIZE).contains(&rules.sizes[1]),
                "adresa alebo dĺžka súboru pre ARM je mimo rozsahu",
            );
            latest::check(program, rules, &mut require);
        }
        _ => require(
            false,
            "program má mať odtlačok, alebo pravidlá namiesto neho",
        ),
    }
    require(
        (1..=MAX_MINUTES).contains(&program.minutes),
        "časový limit je mimo rozsahu",
    );
    // Bez cieľa v parametroch si priečinok určí program sám a môže byť aj hlbšie.
    let mut folder = program.folder.split('\\');
    require(
        folder.all(is_folder) && (program.latest.is_some() || !program.folder.contains('\\')),
        "cieľ má byť názov priečinka v Program Files",
    );
    check_parameters(program, &mut require);
}

fn check_parameters(program: &Program, require: &mut dyn FnMut(bool, &str)) {
    let parameters = program.parameters.as_str();
    let printable = |text: &str| text.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
    require(
        printable(parameters) && program.uninstall.as_deref().is_none_or(printable),
        "parametre môžu mať iba obyčajné znaky",
    );
    if program.latest.is_some() {
        // Nemenný balík cieľ prijať nevie a iné vlastnosti by sa s novou verziou nemuseli znášať.
        require(parameters.is_empty(), "bez odtlačku parametre nemajú byť");
        require(
            program.uninstall.is_none(),
            "parametre na odinštalovanie má mať každý druh okrem MSI",
        );
        return;
    }
    require(
        parameters.matches(TARGET).count() == 1,
        "parametre musia práve raz určiť cieľ ({target}), inak by si ho inštalátor vzal inde",
    );
    require(
        program.uninstall.is_none() == (program.kind == Kind::Msi),
        "parametre na odinštalovanie má mať každý druh okrem MSI",
    );
    let uninstall = program.uninstall.as_deref().unwrap_or_default();
    match program.kind {
        Kind::Msi => require(
            parameters.contains("=\"{target}\"") && !parameters.contains('/'),
            "pri MSI patria do parametrov iba vlastnosti, cieľ v tvare NAZOV=\"{target}\"",
        ),
        Kind::Inno => require(
            parameters.starts_with(INNO)
                && uninstall.starts_with(INNO)
                && INNO_INSTALL
                    .iter()
                    .all(|part| parameters.split(' ').any(|own| own == *part))
                && parameters.contains("/DIR=\"{target}\""),
            "Inno Setup má mať tiché parametre bez reštartu, /ALLUSERS, /RESTARTEXITCODE=3010 a cieľ \
             v tvare /DIR=\"{target}\"",
        ),
        // Cieľ musí byť posledný a bez úvodzoviek, inak ho Nullsoft neprečíta.
        Kind::Nullsoft => require(
            parameters.starts_with("/S ")
                && parameters.ends_with(" /D={target}")
                && uninstall.starts_with("/S"),
            "Nullsoft má mať najprv /S a na konci /D={target}",
        ),
        Kind::Exe => {}
    }
}

/// Adresa `https://server/cesta` bez mena, portu a znakov, ktoré by sa dali čítať dvojako.
fn is_address(url: &str) -> bool {
    let rest = url.strip_prefix("https://");
    let Some((host, path)) = rest.and_then(|rest| rest.split_once('/')) else {
        return false;
    };
    let labels = host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && (label.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    labels
        && path
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'<' | b'>' | b'#'))
}

/// Názov priečinka priamo v `Program Files`. Do priečinkov Windows ani ZORY sa neinštaluje.
fn is_folder(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && name.len() <= 60
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .-+_()".contains(&b))
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.ends_with(['.', ' '])
        && !["windows", "common files", "zora"]
            .iter()
            .any(|own| lower.starts_with(own))
}
