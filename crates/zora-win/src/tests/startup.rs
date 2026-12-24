//! Programy po štarte a aplikácie na pozadí. Výsledok kontroluje PowerShell, nie ZORA.

use windows_sys::Win32::System::Registry::KEY_SET_VALUE;
use zora_core::apply::{Outcome, apply};
use zora_core::background::Background;
use zora_core::catalog::{Edition, Hive, Scope, Setting, embedded};
use zora_core::plan::{Status, plan};
use zora_core::record::Record;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::startup::{Item, Mark, Program, Source, Verdict};
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System};

use super::{WithEdition, found, independent_state, message, permitted, powershell, put};
use crate::ThisComputer;
use crate::registry::Key;
use crate::startup::{list, signature};

/// Skúšobné položky z `programy.ps1`.
const NAMES: [(Source, &str); 5] = [
    (Source::Account, r"ZoraSkuska\konto žltá"),
    (Source::AccountFolder, "ZoraSkuska konto.lnk"),
    (Source::Computer, r"ZoraSkuska\..\počítač"),
    (Source::Computer32, "ZoraSkuska 32"),
    (Source::ComputerFolder, "ZoraSkuska výber.lnk"),
];

fn script(more: &[&str]) -> Vec<String> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/programy.ps1");
    let text = powershell(&[&["-File", script], more].concat());
    text.lines()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

/// Všetky položky aj poznámky o nich, ako ich číta PowerShell.
fn independent() -> Vec<String> {
    script(&[])
}

/// Neškodné položky na všetkých piatich miestach. Zmažú sa samy.
struct Items;

impl Items {
    fn create() -> Self {
        let items = Self;
        script(&["-Vytvor"]);
        items
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        script(&["-Zmaz"]);
    }
}

fn programs() -> Vec<Program> {
    list(&[Scope::Account, Scope::Computer], true).programs
}

fn settings(programs: &[Program]) -> Vec<Setting> {
    programs.iter().map(Program::setting).collect()
}

/// Vykoná voľby každej časti programu zvlášť, tak ako okno a skrytá časť.
fn set(settings: &[Setting]) -> (Vec<Outcome>, Record) {
    let mut system = WithEdition(Some(Edition::Enterprise));
    let mut record = Record::default();
    let mut outcomes = Vec::new();
    for setting in settings {
        let mut save = |_: &Record| Ok(());
        let results = apply(
            &mut system,
            setting.scope,
            &[setting],
            &mut record,
            &mut save,
            &mut |_| {},
        );
        outcomes.extend(results.into_iter().map(|result| result.outcome));
    }
    (outcomes, record)
}

/// Vráti záznam; položky druhej časti programu sa pritom odmietnu, tie sa vynechajú.
fn undo(record: &Record) -> Vec<RevertOutcome> {
    let record = Record::from_json(&record.to_json().unwrap()).unwrap();
    let parts = [Scope::Computer, Scope::Account];
    let results = parts.iter().flat_map(|scope| {
        let results = revert(&mut ThisComputer, *scope, &[], &record, &mut |_| {});
        let own = results.into_iter().map(|result| result.outcome);
        own.collect::<Vec<_>>()
    });
    results
        .filter(|outcome| !matches!(outcome, RevertOutcome::Rejected(_)))
        .collect()
}

#[test]
#[ignore = "zapisuje medzi programy po štarte"]
fn startup_programs_go_off_and_back_at_every_place() {
    let _one = permitted();
    let _items = Items::create();
    // Východiská, aké po sebe nechávajú Nastavenia a Správca úloh; dve položky poznámku nemajú.
    let first = [None, Some(2), Some(0), None, Some(6)];
    let items = NAMES.map(|(source, name)| Item::new(source, name).unwrap());
    for (item, first) in items.iter().zip(first) {
        if let Some(first) = first {
            let mut bytes = [0; 12];
            bytes[0] = first;
            let mark = Mark::read(Some(&bytes)).unwrap();
            put(&Place::Startup(item.clone()), &State::Startup(mark));
        }
    }
    let before = independent();
    let all = programs();
    let own: Vec<Program> = items
        .iter()
        .map(|item| {
            all.iter()
                .find(|p| p.item == *item)
                .expect("položka")
                .clone()
        })
        .collect();
    let mut lines = Vec::new();
    for program in &own {
        assert!(program.on && program.installed, "{program:?}");
        assert!(
            program.file().to_lowercase().ends_with(r"\regedit.exe"),
            "{program:?}"
        );
        assert!(
            program.title.is_some() && program.name() != program.item.name(),
            "{program:?}"
        );
        assert_eq!(program.maker.as_deref(), Some("Microsoft Corporation"));
        lines.push(format!(
            "{}: {}, podpis {}",
            program.item,
            program.name(),
            signature(&program.item)
        ));
    }

    let settings = settings(&own);
    let (outcomes, record) = set(&settings);
    assert_eq!(outcomes, [const { Outcome::Changed }; 5]);
    let after = independent();
    // Pribudli alebo sa zmenili iba poznámky: trojka, tri nuly a dnešný čas. Položky ani súbory nie.
    let changed: Vec<_> = after.iter().filter(|line| !before.contains(line)).collect();
    assert_eq!(changed.len(), 5, "{changed:?}");
    for line in changed {
        assert!(
            line.contains(r"\StartupApproved\") && line.contains("[ZoraSkuska"),
            "{line}"
        );
        let bytes = line.rsplit_once("= Binary ").expect("binárny údaj").1;
        let bytes: Vec<u8> = bytes.split(' ').map(|byte| byte.parse().unwrap()).collect();
        assert_eq!(
            (bytes.len(), &bytes[..4]),
            (12, &[3, 0, 0, 0][..]),
            "{line}"
        );
        let ticks = u64::from_le_bytes(bytes[4..].try_into().unwrap());
        let year = 1601 + ticks / (365 * 24 * 60 * 60 * 10_000_000 + 24 * 60 * 60 * 10_000_000 / 4);
        assert!((2026..2100).contains(&year), "{line}");
    }
    let lost = before.iter().filter(|line| !after.contains(line));
    assert_eq!(lost.count(), 3, "zmizli iba tri pôvodné poznámky");
    assert!(
        programs()
            .iter()
            .filter(|p| items.contains(&p.item))
            .all(|p| !p.on)
    );
    let (again, second) = set(&settings);
    assert_eq!(again, [const { Outcome::AlreadySet }; 5]);
    assert!(second.entries.is_empty());

    // Správca úloh prepíše poznámku už otvorením; jednotku na trojku a naopak, význam ostáva.
    let mut bytes = [0; 12];
    bytes[0] = 1;
    crate::startup::write(&items[0], &Mark::read(Some(&bytes)).unwrap()).unwrap();
    let outcomes = undo(&record);
    assert_eq!(outcomes, [const { RevertOutcome::Restored }; 5]);
    assert_eq!(independent(), before);
    assert_eq!(undo(&record), [const { RevertOutcome::AlreadyOriginal }; 5]);

    // Odinštalovaný program: vrátenie nič nezapíše a je vybavené.
    let (_, record) = set(&settings[..1]);
    let vanished = independent();
    let key = Key::open(
        Hive::CurrentUser,
        Source::Account.key().unwrap(),
        KEY_SET_VALUE,
    );
    key.unwrap().unwrap().delete(NAMES[0].1).unwrap();
    assert!(matches!(undo(&record)[..], [RevertOutcome::Absent(_)]));
    assert_eq!(independent().len(), vanished.len() - 1);
    message("notice", "Programy po štarte na piatich miestach", &lines);
}

#[test]
#[ignore = "vypisuje programy tohto stroja"]
fn startup_programs_of_this_computer_get_advice_and_security_stays() {
    let _one = permitted();
    let before = independent();
    let mut lines = Vec::new();
    for program in programs() {
        let (verdict, why) = program.verdict();
        let signature = signature(&program.item);
        lines.push(format!(
            "{}: {} ({:?}), podpis {signature}: {verdict:?}, {why}",
            program.item,
            program.name(),
            program.maker
        ));
        if verdict != Verdict::Guarded {
            continue;
        }
        let setting = program.setting();
        let item = plan(&WithEdition(Some(Edition::Pro)), [&setting]).remove(0);
        assert!(matches!(item.status, Status::NotApplicable(_)), "{item:?}");
        let (outcomes, record) = set(&[setting]);
        assert!(
            matches!(outcomes[..], [Outcome::NotApplicable(_)]),
            "{outcomes:?}"
        );
        assert!(record.entries.is_empty());
    }
    assert_eq!(independent(), before);
    // Skrytá časť súdi iba podľa príkazu, bez údajov zo súboru; ochranu musí spoznať rovnako.
    let blind = list(&[Scope::Computer], false).programs;
    let seen = |all: &[Program]| -> Vec<Item> {
        let guarded = all.iter().filter(|p| p.verdict().0 == Verdict::Guarded);
        guarded.map(|p| p.item.clone()).collect()
    };
    assert_eq!(seen(&blind), seen(&programs()));
    lines.push(format!("ochrana: {:?}", seen(&blind)));
    message("notice", "Rady k programom po štarte", &lines);
}

#[test]
#[ignore = "mení beh aplikácií na pozadí"]
fn background_choice_is_written_whole_and_deleted_when_it_was_not_there() {
    let _one = permitted();
    let missing = Place::BackgroundApp("Zora.NieJe_8wekyb3d8bbwe".to_owned());
    assert!(matches!(
        ThisComputer.read(&missing),
        Ok(Reading::Absent(_))
    ));
    let settings = embedded().unwrap().settings;
    let places = settings.iter().filter(|setting| setting.group == "pozadie");
    let places = places.map(|setting| setting.operations[0].place().unwrap());
    let (places, missing): (Vec<Place>, Vec<Place>) =
        places.partition(|place| matches!(ThisComputer.read(place), Ok(Reading::Found(_))));
    // To isté, čo ZORA, vidí výpis balíkov aj skript, ktorým sa porovnáva stav počítača.
    let listed = powershell(&[
        "-Command",
        "powershell.exe -NoProfile -Command '(Get-AppxPackage).PackageFamilyName'",
    ]);
    let state = independent_state();
    for (all, here) in [(&places, true), (&missing, false)] {
        for place in all {
            let Place::BackgroundApp(package) = place else {
                panic!("{place:?}");
            };
            let line = format!("pozadie {package} = ");
            assert_eq!(
                listed.lines().any(|app| app.trim() == package),
                here,
                "{package}"
            );
            assert_eq!(
                state.iter().any(|now| now.starts_with(&line)),
                here,
                "{package}"
            );
        }
    }
    let Some(place) = places.first() else {
        return message(
            "notice",
            "Aplikácie na pozadí",
            &["na tomto stroji nie sú".to_owned()],
        );
    };
    let state = |values| State::BackgroundApp(Background(values));
    let exact = |place: &Place| match found(place) {
        State::BackgroundApp(now) => now.0,
        other => panic!("{other:?}"),
    };
    let original = exact(place);
    for values in [
        Some([Some(1), Some(1), Some(1), Some(0), Some(0)]),
        Some([Some(0), None, Some(0), Some(1), None]),
        None,
        Background::NEVER.0,
        original,
    ] {
        put(place, &state(values));
        assert_eq!(exact(place), values);
    }
    let count = format!("aplikácií na tomto konte: {} z 9", places.len());
    message("notice", "Aplikácie na pozadí", &[count]);
}
