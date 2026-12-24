//! Prehľad počítača proti nezávislému zdroju (`prehlad.ps1`), návrh z neho a ich rýchlosť.

use std::time::Instant;

use zora_core::audit::audit;
use zora_core::catalog::{Hive, embedded};
use zora_core::computer::{Battery, Computer};
use zora_core::plan::plan;
use zora_core::startup::{Source, Verdict};
use zora_core::templates;

use super::{message, permitted, powershell};
use crate::ThisComputer;
use crate::computer::read;
use crate::registry::{Key, delete_empty};
use crate::startup::look;

const GB: u64 = 1 << 30;

/// Prehľad v rovnakom tvare, aký vypíše `prehlad.ps1`.
fn lines(computer: &Computer) -> Vec<(&'static str, Option<String>)> {
    let yes_no = |yes| if yes { "áno" } else { "nie" }.to_owned();
    let number = |n: Option<u32>| n.map(|n| n.to_string());
    let build = computer.windows.map(|windows| windows.build);
    let devices = computer.devices.as_ref().map(|devices| {
        let name = |name: &Option<String>| name.clone().unwrap_or_default();
        let devices = devices.iter();
        let mut devices: Vec<_> = devices
            .map(|device| format!("{}:{}", name(&device.name), device.problem))
            .collect();
        devices.sort();
        devices.join(" | ")
    });
    vec![
        (
            "zostava",
            build
                .zip(computer.revision)
                .map(|(build, revision)| format!("{build}.{revision}")),
        ),
        ("vydanie", computer.release.clone()),
        ("vyrobca", computer.maker.clone()),
        ("model", computer.model.clone()),
        ("prenosny", computer.portable.map(yes_no)),
        (
            "bateria",
            computer.battery.map(|b| yes_no(b != Battery::Missing)),
        ),
        ("procesor", computer.processor.clone()),
        ("jadra", number(computer.cores)),
        ("vlakna", number(computer.threads)),
        ("pamat", computer.memory.map(|n| n.div_ceil(GB).to_string())),
        (
            "disk",
            computer.disk.map(|(size, _)| (size / GB).to_string()),
        ),
        ("ssd", computer.solid.map(yes_no)),
        ("standby", computer.modern_standby.map(yes_no)),
        ("zariadenia", devices),
        ("restart", computer.restart.map(yes_no)),
        ("dni", number(computer.uptime_days)),
        ("wifi", computer.wifi.map(yes_no)),
        ("grafika", computer.basic_graphics.map(yes_no)),
        ("po starte", startup(computer)),
    ]
}

/// Zapnuté programy po štarte. CIM ich pozná pod názvom položky, človek pod názvom z údajov súboru.
fn startup(computer: &Computer) -> Option<String> {
    let programs = Source::ALL
        .into_iter()
        .flat_map(|source| look(source, true).unwrap().programs);
    let programs = programs.filter(|own| own.on && own.verdict().0 != Verdict::Guarded);
    let (mut raw, mut named): (Vec<_>, Vec<_>) = programs
        .map(|own| {
            let raw = own.item.name();
            let stem = raw.strip_suffix(".lnk").unwrap_or(raw);
            (stem.to_owned(), own.name())
        })
        .unzip();
    let mut shown = computer.startup.clone()?;
    shown.sort();
    named.sort();
    assert_eq!(shown, named);
    raw.sort();
    Some(raw.join(" | "))
}

/// Iba číta, ale trvá dlho a vypisuje údaje o počítači, preto nepatrí medzi bežné skúšky.
#[test]
#[ignore = "vypisuje údaje o počítači"]
fn overview_agrees_with_windows_and_is_quick() {
    let _one = permitted();
    let mut times = Vec::new();
    let mut computer = Computer::default();
    for _ in 0..5 {
        let start = Instant::now();
        computer = read();
        times.push(start.elapsed().as_millis());
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/prehlad.ps1");
    let independent = powershell(&["-File", script]);
    let find = |wanted: &str| {
        let mut lines = independent
            .lines()
            .filter_map(|line| line.split_once(" = "));
        lines
            .find(|(name, _)| *name == wanted)
            .map(|(_, value)| value.trim())
    };
    let mut report = vec![computer.verdict()];
    report.extend(
        computer
            .rows()
            .iter()
            .map(|(name, value)| format!("{name}: {value}")),
    );
    report.push(format!("trvanie v ms: {times:?}"));
    let mut wrong = Vec::new();
    let mut equal = 0;
    for (name, found) in lines(&computer) {
        let expected = find(name).expect(name);
        match found.as_deref() {
            Some("") if expected == "?" => equal += 1,
            Some(found) if found == expected => equal += 1,
            // Jeden zo zdrojov údaj nemá, nie je čo porovnať.
            None => report.push(format!("ZORA nezistila {name}, CIM: {expected}")),
            _ if expected == "?" => report.push(format!("CIM nevie {name}, ZORA: {found:?}")),
            _ => wrong.push(format!("{name}: ZORA {found:?}, CIM {expected}")),
        }
    }
    let devices = find("zariadeni spolu").unwrap_or_default();
    report.push(format!(
        "rovnakých údajov: {equal}, zariadení spolu: {devices}"
    ));
    let kind = if wrong.is_empty() { "notice" } else { "error" };
    report.extend(wrong.iter().cloned());
    message(kind, "Prehľad počítača", &report);
    assert!(wrong.is_empty() && equal >= 11, "{report:#?}");
    // Cieľ je 100 ms; hranica je voľná, aby skúšku nezhodil zaneprázdnený stroj.
    assert!(times[0] < 1000, "{times:?}");
}

/// Celý návrh tak, ako ho pripraví okno. Iba číta.
#[test]
#[ignore = "vypisuje údaje o počítači"]
fn audit_of_this_computer_is_quick_and_has_reasons() {
    let _one = permitted();
    let catalog = embedded().unwrap().settings;
    let templates = templates::embedded(&catalog).unwrap();
    let mut times = Vec::new();
    let mut found = None;
    for _ in 0..5 {
        let start = Instant::now();
        let computer = read();
        let facts = start.elapsed().as_millis();
        found = Some(audit(&computer, &plan(&ThisComputer, &catalog), &templates));
        times.push(format!(
            "{} (z toho fakty {facts})",
            start.elapsed().as_millis()
        ));
    }
    let found = found.unwrap();
    let mut report = vec![
        found.summary.clone(),
        format!("trvanie v ms: {}", times.join(", ")),
    ];
    let line = |kind: &str, what: &str, why: &str| format!("{kind}: {what}, lebo {why}");
    for advice in &found.advice {
        report.push(line("urob sám", &advice.what, &advice.why));
    }
    for proposal in found.proposals {
        let (set, leave) = (proposal.set.len(), proposal.leave.len());
        assert!(set + leave > 0);
        let name = proposal.name;
        report.push(format!(
            "{name}: navrhuje {set}, nenavrhuje {leave}, platí {}",
            proposal.done
        ));
        for advice in proposal.set.iter().filter(|_| proposal.recommended) {
            report.push(line("navrhuje", &advice.what, &advice.why));
        }
    }
    message("notice", "Návrh pre tento stroj", &report);
}

/// Program, ktorý si človek vypol v Správcovi úloh, sa po štarte nespúšťa, preto sa nepočíta.
#[test]
#[ignore = "zapisuje medzi programy po štarte"]
fn startup_programs_follow_the_choice_of_the_user() {
    let _one = permitted();
    let (run, notes) = (Source::Account.key().unwrap(), Source::Account.notes());
    let [on, off, new] = ["ZoraSkuska A", "ZoraSkuska B", "ZoraSkuska C"];
    let open = |key: &str| Key::create(Hive::CurrentUser, key).unwrap();
    let text: Vec<u8> = "vymyslený.exe\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for name in [on, off, new] {
        open(run).0.set(name, 1, &text).unwrap();
    }
    let (approved, created) = open(notes);
    // Takto si voľbu značí Správca úloh; druhé číslo je čas vypnutia.
    approved
        .set(on, 3, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        .unwrap();
    approved
        .set(off, 3, &[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])
        .unwrap();
    let programs = read().startup.unwrap();
    for name in [on, off, new] {
        open(run).0.delete(name).unwrap();
        approved.delete(name).unwrap();
    }
    drop(approved);
    if created {
        delete_empty(Hive::CurrentUser, notes).unwrap();
    }
    let has = |name: &str| programs.iter().any(|program| program == name);
    assert!(has(on) && !has(off) && has(new), "{programs:?}");
    assert!(
        !read()
            .startup
            .unwrap()
            .iter()
            .any(|p| p.starts_with("ZoraSkuska"))
    );
}
