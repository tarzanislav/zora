//! Pred a po na skutočnom Windows: zmena, ktorú skúška pozná, musí byť v číslach presne taká a meranie
//! musí byť rýchle. Počty porovná s PowerShellom.

use std::fs::{self, File};
use std::thread::sleep;
use std::time::{Duration, Instant};

use zora_core::catalog::{Hive, ServiceStart};
use zora_core::comparison::{Moment, Row, Stored};
use zora_core::startup::Source;
use zora_core::state::{Place, ServiceState, State};

use super::{found, message, permitted, powershell, put};
use crate::measure::{free_space, measure, now};
use crate::registry::Key;
use crate::service::running;

const GB: u64 = 1 << 30;
const ITEM: &str = "ZoraSkuska porovnanie";

/// Služby si Windows zapína aj sám, jedno porovnanie preto nič nedokazuje. Stačí, keď raz sedí.
fn settles(mut agrees: impl FnMut() -> Result<(), String>) {
    let mut problems = Vec::new();
    for _ in 0..8 {
        match agrees() {
            Ok(()) => return,
            Err(problem) => problems.push(problem),
        }
        sleep(Duration::from_secs(1));
    }
    panic!("{problems:?}");
}

#[test]
#[ignore = "vypína službu a zapisuje medzi programy po štarte"]
fn comparison_shows_exactly_what_the_test_changed() {
    let _one = permitted();
    // Číta to isté, čo PowerShell.
    let script = "@(Get-Service | Where-Object Status -ne Stopped).Count";
    settles(|| {
        let before = running().unwrap();
        let shown: u32 = powershell(&["-Command", script]).trim().parse().unwrap();
        let after = running().unwrap();
        let agrees = (before.min(after)..=before.max(after)).contains(&shown);
        agrees
            .then_some(())
            .ok_or(format!("{before}, {shown}, {after}"))
    });

    // Zastavená služba je presne o jednu menej.
    let names = ["Spooler", "Themes", "SysMain", "LanmanServer"];
    let mut services = names
        .map(|name| Place::Service(name.to_owned()))
        .into_iter();
    let (place, original) = services
        .find_map(|place| match crate::service::read(place_name(&place)) {
            Ok(zora_core::system::Reading::Found(State::Service(state)))
                if state.running == Some(true) =>
            {
                Some((place, state))
            }
            _ => None,
        })
        .expect("bežiaca služba");
    let stopped = ServiceState {
        start: ServiceStart::Disabled,
        running: Some(false),
    };
    settles(|| {
        let before = running().unwrap();
        put(&place, &State::Service(stopped.clone()));
        let after = running().unwrap();
        put(&place, &State::Service(original.clone()));
        (before == after + 1)
            .then_some(())
            .ok_or(format!("{before} → {after}"))
    });
    assert_eq!(found(&place), State::Service(original));

    // Program po štarte navyše a zabraté miesto.
    let before = measure(None);
    let drive = std::env::var("SystemDrive").unwrap();
    let file = format!("{drive}\\zora-skuska-miesto");
    File::create(&file).unwrap().set_len(2 * GB).unwrap();
    let (key, _) = Key::create(Hive::CurrentUser, Source::Account.key().unwrap()).unwrap();
    let text = "vymyslený.exe\0".encode_utf16().flat_map(u16::to_le_bytes);
    key.set(ITEM, 1, &text.collect::<Vec<u8>>()).unwrap();
    let mut stored = Stored::begin(before, None);
    stored.last.finish(measure(None));
    key.delete(ITEM).unwrap();
    fs::remove_file(&file).unwrap();
    let rows = stored.last.rows();
    let lines: Vec<String> = rows.iter().map(Row::line).collect();
    let startup = rows.iter().find(|row| row.name == "Programy po štarte");
    assert_eq!(startup.unwrap().difference, "o 1 viac", "{lines:?}");
    let disk = rows[0].difference.strip_prefix("o ").expect("miesto");
    let disk = disk.strip_suffix(" GB menej").expect("menej miesta");
    let taken: f64 = disk.replace(',', ".").parse().unwrap();
    assert!((1.8..2.6).contains(&taken), "{lines:?}");
    // Po upratovaní po skúške sa rovnaké porovnanie vráti k nule.
    stored.last.finish(measure(None));
    assert_eq!(stored.last.rows()[1].difference, "bez zmeny");
    message("notice", "Pred a po so známou zmenou", &lines);
}

fn place_name(place: &Place) -> &str {
    match place {
        Place::Service(name) => name,
        other => panic!("{other:?}"),
    }
}

/// Celé meranie smie trvať najviac 300 ms.
#[test]
#[ignore = "meria čas"]
fn measuring_is_quick_and_complete() {
    let _one = permitted();
    let mut times = Vec::new();
    for _ in 0..9 {
        let start = Instant::now();
        let snapshot = measure(None);
        times.push(start.elapsed().as_millis());
        assert!(
            snapshot.free.is_some() && snapshot.startup.is_some() && snapshot.services.is_some(),
            "{snapshot:?}"
        );
    }
    let first = times[0];
    times.sort_unstable();
    let computer = free_space(None);
    assert!(computer.free.is_some() && computer.startup.is_none() && computer.services.is_none());
    let mut lines = vec![format!("prvé {first} ms, všetky {times:?}")];

    let start = now();
    let mut counts = Vec::new();
    for _ in 0..7 {
        counts.push(running().unwrap());
        sleep(Duration::from_secs(5));
    }
    let end = now();
    lines.push(format!("spustené služby po piatich sekundách: {counts:?}"));
    // Čas od štartu aj hodiny idú spolu, podľa toho sa pozná reštart.
    let passed = |of: fn(Moment) -> u64| of(end) - of(start);
    let drift = passed(|at| at.time).abs_diff(passed(|at| at.uptime));
    assert!(drift < 2000, "{drift}");
    let log = "Microsoft-Windows-Diagnostics-Performance/Operational";
    let script = format!(
        "$l = Get-WinEvent -ListLog '{log}'; $l.IsEnabled; $l.SecurityDescriptor; \
         @(Get-WinEvent -FilterHashtable @{{ LogName = '{log}'; Id = 100 }} -ErrorAction SilentlyContinue).Count"
    );
    lines.push(powershell(&["-Command", &script]));
    message("notice", "Pred a po: trvanie a kolísanie", &lines);
    assert!(times[times.len() / 2] < 300, "{times:?}");
}
