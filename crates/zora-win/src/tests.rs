//! Skúšky na skutočnom Windows.
//!
//! Bežné skúšky iba čítajú. Tie, ktoré počítač menia, sú označené `#[ignore]` a navyše vyžadujú
//! premennú prostredia; patria iba na jednorazový stroj, kde ich spúšťa GitHub.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows_sys::Win32::System::Registry::{REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ};
use windows_sys::Win32::System::SystemInformation::{
    ComputerNameDnsHostname, ComputerNameNetBIOS, ComputerNamePhysicalDnsHostname,
    ComputerNamePhysicalNetBIOS,
};
use zora_core::Progress;
use zora_core::apply::{Outcome, apply};
use zora_core::catalog::{
    Edition, ExplorerOption, Hive, Operation, RegistryData, Scope, ServiceStart, Setting,
    VisualEffect, embedded, load,
};
use zora_core::describe::Words;
use zora_core::names::{Name, Named};
use zora_core::plan::{Status, plan};
use zora_core::record::{Change, Entry, Record};
use zora_core::revert::{RevertOutcome, revert};
use zora_core::sounds::Sounds;
use zora_core::state::{Place, PowerValues, ServiceState, State, TimeZoneState};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::ThisComputer;
use crate::network;
use crate::records::ComputerRecords;
use crate::registry::Key;

mod computer;
mod connection;
mod drive;
mod hash;
#[cfg(feature = "kluce")]
mod keys;
mod measure;
mod package;
mod packages;
mod programs;
mod restore_point;
mod smb1;
mod startup;
mod watch;

const PERMISSION: &str = "ZORA_ALLOW_SYSTEM_CHANGES";

/// Dovolí skúške meniť počítač. Všetky menia ten istý, preto bežia po jednej.
fn permitted() -> MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    assert!(
        std::env::var(PERMISSION).as_deref() == Ok("1"),
        "táto skúška mení nastavenia Windows, preto nič neurobila; spúšťaj ju iba na jednorazovom stroji s {PERMISSION}=1"
    );
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Správa viditeľná priamo pri zmene na GitHube.
fn message(kind: &str, title: &str, lines: &[String]) {
    let text = lines.join("\n").replace('%', "%25").replace('\n', "%0A");
    println!("\n::{kind} title={title}::{text}");
}

fn powershell(args: &[&str]) -> String {
    let output = Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive"])
        .args(args)
        .output()
        .expect("PowerShell");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "PowerShell: {text} {errors}");
    text
}

/// Stav počítača odčítaný nástrojmi Windows, nezávisle od ZORY.
fn independent_state() -> Vec<String> {
    state_script(&[])
}

fn state_script(more: &[&str]) -> Vec<String> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/stav.ps1");
    powershell(&[&["-File", script], more].concat())
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

fn found(place: &Place) -> State {
    match ThisComputer.read(place) {
        Ok(Reading::Found(state)) => state,
        other => panic!("{place:?}: {other:?}"),
    }
}

/// Zapíše stav a overí, že presne ten sa aj prečíta.
#[track_caller]
fn put(place: &Place, state: &State) {
    assert_eq!(
        ThisComputer.write(place, state),
        Ok(()),
        "{place:?} {state:?}"
    );
    assert_eq!(found(place), *state, "{place:?}");
}

// ---- skúšky, ktoré iba čítajú ----

#[test]
fn version_is_plausible() {
    let windows = ThisComputer.windows().unwrap();
    assert!((22000..99999).contains(&windows.build), "{windows:?}");
}

#[test]
fn time_zone_has_a_name_for_people() {
    let name = |id| ThisComputer.time_zone_name(id);
    assert!(
        name("Central Europe Standard Time")
            .unwrap()
            .starts_with("(UTC+01:00) ")
    );
    assert_eq!(name("Take pasmo nie je"), None);
}

#[test]
fn whole_catalog_can_be_read() {
    // Windows Server body obnovenia nemá.
    let server = ThisComputer.windows().unwrap().edition.is_none();
    for setting in embedded().unwrap().settings {
        for operation in &setting.operations {
            // Písmeno sieťového disku a server určí až človek.
            if let Some(place) = operation.place()
                && !(server && place == Place::RestorePoint)
            {
                let now = ThisComputer.read(&place);
                assert!(now.is_ok(), "{place:?}: {now:?}");
            }
        }
    }
}

#[test]
fn missing_things_are_told_apart() {
    let service = Place::Service("ZoraTakaSluzbaNieJe".to_owned());
    assert!(matches!(
        ThisComputer.read(&service),
        Ok(Reading::Absent(_))
    ));
    let power = Place::Power {
        subgroup: "00000000-0000-0000-0000-000000000001".to_owned(),
        setting: "00000000-0000-0000-0000-000000000002".to_owned(),
    };
    assert!(matches!(ThisComputer.read(&power), Ok(Reading::Absent(_))));
    let key = value(Hive::LocalMachine, "Nic");
    assert_eq!(found(&key), State::Registry(None));
}

#[test]
fn ordinary_computer_has_a_name_and_a_group() {
    let State::Name(name) = found(&Place::ComputerName) else {
        panic!("názov počítača je iného druhu");
    };
    assert!(Named::Computer.may_exist(&name) && ThisComputer.active_name() == Some(name));
    let State::Name(group) = found(&Place::Workgroup) else {
        panic!("skupina je iného druhu");
    };
    assert!(Named::Workgroup.may_exist(&group));
}

#[test]
fn name_with_a_nul_is_refused() {
    let registry = |key: &str, value: &str| Place::Registry {
        hive: Hive::CurrentUser,
        key: key.to_owned(),
        value: value.to_owned(),
    };
    for place in [
        registry("Software\0x", "Vzor"),
        registry("Software", "Vzor\0x"),
        Place::Service("EventLog\0x".to_owned()),
    ] {
        assert!(ThisComputer.read(&place).is_err(), "{place:?}");
    }
}

#[test]
fn sounds_are_read_without_alarms_and_logon() {
    let State::Sounds(sounds) = found(&Place::Sounds) else {
        panic!("zvuky sú iného druhu");
    };
    let events = &sounds.programs[".Default"];
    assert!(sounds.scheme.is_some() && events.contains_key("SystemHand"));
    assert!(!events.contains_key("WindowsLogon"));
    assert!(events.keys().all(|event| !event.contains("Looping")));
}

// ---- skúšky, ktoré počítač menia ----

const KEY: &str = r"Software\ZORA-skuska\Vnorený";

fn value(hive: Hive, name: &str) -> Place {
    Place::Registry {
        hive,
        key: KEY.to_owned(),
        value: name.to_owned(),
    }
}

#[test]
#[ignore = "mení register"]
fn registry_keeps_type_and_data() {
    let _one = permitted();
    let long = "ž".repeat(30_000);
    for hive in [Hive::CurrentUser, Hive::LocalMachine] {
        let place = value(hive, "Vzor");
        // Kľúč ešte neexistuje; mazanie nesmie zlyhať ani ho vytvoriť.
        put(&place, &State::Registry(None));
        for data in [
            RegistryData::Dword(0),
            RegistryData::Dword(u32::MAX),
            RegistryData::Qword(u64::MAX - 1),
            RegistryData::String(String::new()),
            RegistryData::String("príklad 😀 %TEMP%".to_owned()),
            RegistryData::ExpandString("%SystemRoot%\\x".to_owned()),
            RegistryData::String(long.clone()),
        ] {
            put(&place, &State::Registry(Some(data)));
        }
        put(&place, &State::Registry(None));
        put(&place, &State::Registry(None));
    }

    // Údaje, ktoré v registri nemajú byť, ale môžu.
    let (key, _) = Key::create(Hive::CurrentUser, KEY).unwrap();
    let place = value(Hive::CurrentUser, "Zvláštne");
    for (kind, bytes) in [
        (REG_DWORD, &[1, 2, 3][..]),
        (REG_DWORD, &[]),
        (REG_BINARY, &[1, 2, 3, 4]),
        (REG_SZ, b"a"),
        (REG_SZ, b"a\0\0\0b\0\0\0"),
        (REG_EXPAND_SZ, &[0x00, 0xD8, 0, 0]),
    ] {
        key.set("Zvláštne", kind, bytes).unwrap();
        assert_eq!(
            ThisComputer.read(&place),
            Err(SystemError::UnexpectedType),
            "{kind} {bytes:?}"
        );
    }
    // Chýbajúca ukončovacia nula nie je chyba a nesmie sa čítať za koniec údaja.
    for (bytes, text) in [(&[][..], ""), (b"a\0b\0", "ab")] {
        key.set("Zvláštne", REG_SZ, bytes).unwrap();
        let expected = RegistryData::String(text.to_owned());
        assert_eq!(found(&place), State::Registry(Some(expected)));
    }
    key.set("Zvláštne", REG_SZ, &vec![b'a'; 100_000]).unwrap();
    assert!(matches!(
        ThisComputer.read(&place),
        Err(SystemError::Other(_))
    ));
    drop(key);
    powershell(&[
        "-Command",
        r"Remove-Item -Recurse HKCU:\Software\ZORA-skuska, HKLM:\Software\ZORA-skuska",
    ]);
}

#[test]
#[ignore = "mení register"]
fn computer_records_are_strict_and_never_shared() {
    let _one = permitted();
    let records = ComputerRecords {
        key: r"SOFTWARE\ZORA-skuska\Behy",
    };
    assert_eq!(records.names(), Ok(vec![]));

    // Osem ZOR naraz si berie rovnaké čísla; každé smie dostať iba jedna.
    let claimed: usize = std::thread::scope(|scope| {
        let claims = || (0..50).filter(|n| records.claim(*n).unwrap()).count();
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(claims)).collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .sum()
    });
    assert_eq!(claimed, 50);
    assert_eq!(records.names().unwrap().len(), 50);

    assert_eq!(records.read(7), Ok(None));
    for text in ["{}", "", "ž😀\n\"x\"", &"a".repeat(500_000)] {
        records.write(7, text).unwrap();
        assert_eq!(records.read(7).unwrap().as_deref(), Some(text));
    }
    assert!(records.write(7, &"a".repeat(600_000)).is_err());
    assert_eq!(records.read(8), Ok(None));
    assert!(records.write(50, "{}").is_err() && records.read(50).is_err());

    // Hodnota iného druhu, neplatný text a priveľký údaj sa neuznajú.
    let (key, new) = Key::create(Hive::LocalMachine, &format!(r"{}\9", records.key)).unwrap();
    assert!(!new);
    for (kind, bytes) in [
        (REG_DWORD, vec![1, 0, 0, 0]),
        (REG_BINARY, b"{\0}\0\0\0".to_vec()),
        (REG_EXPAND_SZ, b"{\0}\0\0\0".to_vec()),
        (REG_SZ, b"{\0\0\0}\0\0\0".to_vec()),
        (REG_SZ, vec![b'a'; 1024 * 1024 + 2]),
    ] {
        key.set("Zaznam", kind, &bytes).unwrap();
        assert!(records.read(9).is_err(), "{kind}");
    }
    drop(key);
    for number in 0..51 {
        records.remove(number).unwrap();
    }
    assert_eq!(records.names(), Ok(vec![]));
    powershell(&[
        "-Command",
        r"Remove-Item -Recurse HKLM:\Software\ZORA-skuska",
    ]);
}

#[test]
#[ignore = "mení službu"]
fn service_changes_start_and_really_stops() {
    let _one = permitted();
    let place = Place::Service("RemoteRegistry".to_owned());
    let original = found(&place);
    let state = |start, running| {
        State::Service(ServiceState {
            start,
            running: Some(running),
        })
    };
    // Prvý stav zastaví službu, ktorá možno beží; ostatné skúšajú všetky prechody.
    put(&place, &state(ServiceStart::Disabled, false));
    put(&place, &state(ServiceStart::Manual, true));
    put(&place, &state(ServiceStart::AutomaticDelayed, true));
    put(&place, &state(ServiceStart::Automatic, false));
    put(&place, &state(ServiceStart::Disabled, false));
    // Bez pokynu o behu sa beh nemení.
    let only_start = State::Service(ServiceState {
        start: ServiceStart::Manual,
        running: None,
    });
    assert_eq!(ThisComputer.write(&place, &only_start), Ok(()));
    assert_eq!(found(&place), state(ServiceStart::Manual, false));
    put(&place, &original);
}

#[test]
#[ignore = "zakladá a maže službu"]
fn service_that_cannot_start_or_vanished_does_not_block_the_return() {
    let _one = permitted();
    let name = "ZoraSkuska";
    let create =
        format!(r"New-Service {name} C:\nie-je\sluzba.exe -StartupType Disabled | Out-Null");
    powershell(&["-Command", &create]);
    let setting = format!(
        r#"{{ "format": 1,
        "groups": [{{ "id": "vymyslena", "name": "Vymyslená" }}], "settings": [{{
        "id": "skuska.prva", "group": "vymyslena", "recommended": true, "name": "Vymyslené", "description": "Iba na skúšku.",
        "side_effect": "Žiadny.", "restart": "none", "scope": "computer",
        "editions": ["education"], "min_build": 22000,
        "sources": ["https://learn.microsoft.com/en-us/windows/priklad"],
        "documented": true, "reversible": true, "weakens_security": false,
        "operations": [{{ "service": {{ "label": "Vymyslená", "name": "{name}", "start": "disabled", "stop": true }} }}] }}] }}"#
    );
    let settings = load([("skuska.json", setting.as_str())]).unwrap().settings;
    let state = |start, running| {
        State::Service(ServiceState {
            start,
            running: Some(running),
        })
    };
    let place = Place::Service(name.to_owned());
    let mut record = Record::default();
    record.entries.push(Entry {
        setting: "skuska.prva".to_owned(),
        changes: vec![Change {
            place: place.clone(),
            original: state(ServiceStart::Manual, true),
            applied: state(ServiceStart::Disabled, false),
        }],
    });
    let undo = || {
        let computer = Scope::Computer;
        let mut results = revert(&mut ThisComputer, computer, &settings, &record, &mut |_| {});
        results.remove(0).outcome
    };
    let refused = undo();
    let after = found(&place);
    powershell(&["-Command", &format!("Remove-Service {name}")]);
    let vanished = undo();
    assert!(
        matches!(refused, RevertOutcome::NotStarted(_)),
        "{refused:?}"
    );
    assert_eq!(after, state(ServiceStart::Manual, false));
    assert!(matches!(vanished, RevertOutcome::Absent(_)), "{vanished:?}");
    message(
        "notice",
        "Služba, ktorá sa nespustí",
        &[format!("{refused:?}"), format!("{vanished:?}")],
    );
}

#[test]
#[ignore = "mení napájanie"]
fn battery_values_are_written_even_without_a_battery() {
    let _one = permitted();
    let subgroup = "7516b95f-f776-4464-8c53-06167f40cc99";
    let setting = "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e";
    let read = || match crate::power::read_plans(subgroup, setting, true) {
        Ok(Reading::Found(State::Power(plans))) => plans,
        other => panic!("{other:?}"),
    };
    let original = read();
    assert!(original.len() > 1);
    let mut wanted = original.clone();
    for (index, values) in wanted.values_mut().enumerate() {
        *values = PowerValues {
            ac: values.ac,
            dc: Some(1000 + index as u32),
        };
    }
    crate::power::write(subgroup, setting, &wanted).unwrap();
    assert_eq!(read(), wanted);
    crate::power::write(subgroup, setting, &original).unwrap();
    assert_eq!(read(), original);
}

#[test]
#[ignore = "mení časové pásmo"]
fn time_zone_changes_with_and_without_daylight_saving() {
    let _one = permitted();
    let original = found(&Place::TimeZone);
    let zone = |id: &str, automatic_daylight_saving| {
        State::TimeZone(TimeZoneState {
            id: id.to_owned(),
            automatic_daylight_saving,
        })
    };
    put(&Place::TimeZone, &zone("Tokyo Standard Time", true));
    put(
        &Place::TimeZone,
        &zone("Central Europe Standard Time", false),
    );
    put(
        &Place::TimeZone,
        &zone("Central Europe Standard Time", true),
    );
    let unknown = zone("Také pásmo nie je", true);
    assert!(ThisComputer.write(&Place::TimeZone, &unknown).is_err());
    assert_eq!(
        found(&Place::TimeZone),
        zone("Central Europe Standard Time", true)
    );
    put(&Place::TimeZone, &original);
}

#[test]
#[ignore = "mení vizuálne efekty a Prieskumníka"]
fn every_switch_goes_both_ways() {
    let _one = permitted();
    let effects = [
        VisualEffect::WindowAnimation,
        VisualEffect::ClientAreaAnimation,
        VisualEffect::MenuAnimation,
        VisualEffect::MenuFade,
        VisualEffect::ComboBoxAnimation,
        VisualEffect::ListBoxSmoothScrolling,
        VisualEffect::SelectionFade,
        VisualEffect::TooltipAnimation,
        VisualEffect::CursorShadow,
        VisualEffect::DropShadow,
        VisualEffect::DragFullWindows,
    ];
    let mut places = effects.map(Place::SystemParameter).to_vec();
    places.push(Place::Explorer(ExplorerOption::ShowFileExtensions));
    let before: Vec<State> = places.iter().map(found).collect();
    for (place, state) in places.iter().zip(&before) {
        let State::Switch(enabled) = *state else {
            panic!("{state:?}");
        };
        put(place, &State::Switch(!enabled));
        put(place, state);
    }
    let after: Vec<State> = places.iter().map(found).collect();
    assert_eq!(after, before);
}

#[test]
#[ignore = "mení názov disku"]
fn volume_label_is_exact_up_to_32_characters() {
    let _one = permitted();
    let original = found(&Place::VolumeLabel);
    let label = |text: &str| State::Label(text.to_owned());
    // Prázdny názov, najdlhší dovolený, aj to, čo ZORA nepustí, no pôvodný názov to mať môže.
    for text in ["", "WIN11", "win11", &"ž".repeat(32), " a*b? ", "😀"] {
        put(&Place::VolumeLabel, &label(text));
    }
    let long = label(&"a".repeat(33));
    assert!(ThisComputer.write(&Place::VolumeLabel, &long).is_err());
    assert_eq!(found(&Place::VolumeLabel), label("😀"));
    put(&Place::VolumeLabel, &original);
}

/// Prepínač, ktorý používa nastavenie Windows: zapne alebo vypne samotné Lepkavé klávesy.
fn sticky_keys(flags: Option<u32>) -> u32 {
    use windows_sys::Win32::UI::Accessibility::STICKYKEYS;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETSTICKYKEYS, SPI_SETSTICKYKEYS, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let size = size_of::<STICKYKEYS>() as u32;
    let mut keys = STICKYKEYS {
        cbSize: size,
        dwFlags: flags.unwrap_or_default(),
    };
    let (action, save) = match flags {
        Some(_) => (SPI_SETSTICKYKEYS, SPIF_UPDATEINIFILE),
        None => (SPI_GETSTICKYKEYS, 0),
    };
    // SAFETY: obe otázky pracujú so štruktúrou STICKYKEYS, ktorej dĺžka sedí a volanie prežije.
    let done = unsafe { SystemParametersInfoW(action, size, (&raw mut keys).cast(), save) };
    assert_ne!(done, 0);
    keys.dwFlags
}

#[test]
#[ignore = "mení Lepkavé klávesy"]
fn sticky_keys_shortcut_changes_alone_and_never_when_in_use() {
    let _one = permitted();
    let (on, shortcut) = (0x1, 0x4);
    let place = Place::StickyKeysShortcut;
    let original = sticky_keys(None);
    sticky_keys(Some(original | shortcut));
    let flags = sticky_keys(None);
    put(&place, &State::Switch(false));
    assert_eq!(sticky_keys(None), flags & !shortcut);
    put(&place, &State::Switch(true));
    assert_eq!(sticky_keys(None), flags);

    // Človek funkciu používa: voľba sa ho netýka a nezapíše sa nič, ani pri vrátení.
    sticky_keys(Some(flags | on));
    let catalog = embedded().unwrap().settings;
    let setting = catalog.iter().find(|s| s.id == "konto.lepkave-klavesy");
    let status = plan(&ThisComputer, setting).remove(0).status;
    assert!(matches!(ThisComputer.read(&place), Ok(Reading::Absent(_))));
    if ThisComputer.windows().unwrap().edition.is_some() {
        let Status::NotApplicable(reason) = status else {
            panic!("{status:?}");
        };
        assert!(reason.to_string().contains("sú zapnuté"), "{reason}");
    }
    for enabled in [false, true] {
        assert!(ThisComputer.write(&place, &State::Switch(enabled)).is_err());
    }
    assert_eq!(sticky_keys(None), flags | on);
    sticky_keys(Some(original));
    assert_eq!(sticky_keys(None), original);
}

/// Čo má po nastavení celého katalógu ukázať Windows: začiatok názvu riadku a hodnota.
const EXPECTED: &[(&str, &str)] = &[
    ("pasmo =", "Central Europe Standard Time"),
    ("pasmo DynamicDaylightTimeDisabled", "0"),
    ("siet 3c0bc021", "900"),
    ("siet 29f6c1db", "0"),
    ("siet 7bc4a2f9", "0"),
    ("siet 5ca83367", "0"),
    ("siet 7648efa3", "3"),
    ("siet 12bbebe6", "0"),
    ("siet 48e6b7a6", "0"),
    ("siet ee12f906", "0"),
    ("edge pozadie", "DWord 0"),
    ("edge start", "DWord 0"),
    ("prehravanie =", "DWord 255"),
    ("pomoc", "DWord 0"),
    ("sluzba", "Disabled Stopped False"),
    ("pripony skryte", "DWord 0"),
    ("obsah pri tahani", "String 0"),
    ("skupina", "SKUPINA"),
    ("nazov novy", "String PC-01"),
    ("minimalizacia", "String 0"),
    ("efekty", "0 0 0"),
    (r"ikony\NewStartPanel [", "DWord 0"),
    (r"zvuky\Schemes []", "String .None"),
    (
        r"zvuky\Schemes\Apps\.Default\SystemHand\.Current []",
        "String",
    ),
    ("zvuk pri spusteni", "DWord 1"),
    ("disk", "WIN11"),
    ("lepkave", "String 506"),
];

/// Tento počítač s inou edíciou. Windows Server katalóg nepozná, takže by sa na ňom nevyskúšalo
/// nič; takto sa overia aspoň volania Windows, nie platnosť volieb.
struct WithEdition(Option<Edition>);

impl System for WithEdition {
    fn windows(&self) -> Result<Windows, SystemError> {
        ThisComputer.windows().map(|windows| Windows {
            edition: self.0,
            ..windows
        })
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        ThisComputer.read(place)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        ThisComputer.write(place, state)
    }
}

/// Vráti pôvodné stavy, aj keď skúška spadne.
struct PutBack([(Place, State); 2]);

impl Drop for PutBack {
    fn drop(&mut self) {
        for (place, state) in &self.0 {
            let _ = ThisComputer.write(place, state);
        }
    }
}

/// Ako Windows názvy naozaj ukazuje pred reštartom a či znesú každé poradie zmien.
#[test]
#[ignore = "mení názov počítača a skupinu"]
fn names_change_before_a_restart_and_go_back() {
    let _one = permitted();
    let named = |name: &str| State::Name(Name(name.to_owned()));
    let kinds = [
        ("NetBIOS", ComputerNameNetBIOS),
        ("DNS", ComputerNameDnsHostname),
        ("PhysicalNetBIOS", ComputerNamePhysicalNetBIOS),
        ("PhysicalDNS", ComputerNamePhysicalDnsHostname),
    ];
    let names = || kinds.map(|(_, kind)| network::computer_name(kind).unwrap());
    let independent = || {
        let state = independent_state().into_iter();
        let names = state.filter(|line| line.starts_with("nazov") || line.starts_with("skupina"));
        names.collect::<Vec<_>>()
    };
    let (computer, group) = (found(&Place::ComputerName), found(&Place::Workgroup));
    let (before, before_windows) = (names(), independent());
    let active = ThisComputer.active_name();
    // Aj po neúspechu musí stroj ostať so svojimi názvami.
    let _back = PutBack([
        (Place::ComputerName, computer.clone()),
        (Place::Workgroup, group.clone()),
    ]);

    put(&Place::Workgroup, &named("SKUPINA"));
    put(&Place::ComputerName, &named("PC-01"));
    // skupina aj vtedy, keď už nový názov počítača čaká na reštart
    put(&Place::Workgroup, &named("SKUPINA-2"));
    put(&Place::ComputerName, &named("pc-02"));
    let after = names();
    let line = |((kind, _), (from, to)): (&(&str, i32), (&String, &String))| {
        let state = match (from == to, to.eq_ignore_ascii_case("pc-02")) {
            (true, _) => "ostáva starý",
            (_, true) => "hneď nový",
            _ => "INÝ",
        };
        format!("GetComputerNameExW {kind}: {state}")
    };
    let lines: Vec<_> = kinds
        .iter()
        .zip(before.iter().zip(&after))
        .map(line)
        .collect();
    message("notice", "Názov počítača pred reštartom", &lines);
    let active_after = ThisComputer.active_name();
    let middle = independent();

    put(&Place::ComputerName, &computer);
    put(&Place::Workgroup, &group);
    assert_eq!(names(), before);
    assert_eq!(independent(), before_windows);
    assert_eq!(
        active_after, active,
        "platný názov sa zmenil ešte pred reštartom"
    );
    let has = |line: &str| middle.iter().any(|other| other.eq_ignore_ascii_case(line));
    assert!(has("skupina = SKUPINA-2") && has("nazov novy netbios = String PC-02"));
    assert!(has("nazov novy dns = String pc-02"));
}

/// Názov, ktorý Windows neprijme, nesmie nič zmeniť.
#[test]
#[ignore = "skúša zmeniť názov počítača a skupinu"]
fn windows_refuses_a_bad_name_without_a_change() {
    let _one = permitted();
    for place in [Place::ComputerName, Place::Workgroup] {
        let before = found(&place);
        let mut lines = Vec::new();
        for bad in ["", "A/B", "A\0B"] {
            let result = ThisComputer.write(&place, &State::Name(Name(bad.to_owned())));
            let now = ThisComputer.read(&place);
            let _ = ThisComputer.write(&place, &before);
            lines.push(format!("{bad:?}: {result:?}"));
            assert_eq!(
                now,
                Ok(Reading::Found(before.clone())),
                "{bad:?} {result:?}"
            );
            assert!(result.is_err(), "{place:?} {bad:?}");
        }
        message("notice", &format!("Windows odmietol {place:?}"), &lines);
    }
}

#[test]
#[ignore = "mení všetko, čo pozná katalóg"]
fn whole_catalog_is_set_and_reverted_exactly() {
    let _one = permitted();
    let mut catalog = embedded().unwrap().settings;
    // Sieťový disk potrebuje server, má vlastnú skúšku. Vlastnú má aj voľba, ktorá sa s inou vylučuje, bod
    // obnovenia a SMB 1.
    let special = |setting: &Setting| {
        let mut operations = setting.operations.iter();
        operations.any(|operation| matches!(operation, Operation::Special(_)))
    };
    catalog.retain(|setting| {
        setting.drive_example().is_none() && setting.excludes.is_empty() && !special(setting)
    });
    for setting in &mut catalog {
        let example = setting.field().map(|field| field.example.clone());
        *setting = setting.filled(example.as_deref()).unwrap();
    }
    let words = Words {
        catalog: &catalog,
        system: &ThisComputer,
    };
    // Každá časť programu zvlášť, tak ako ich potom vykoná skrytá časť a okno.
    let parts = [Scope::Computer, Scope::Account].map(|scope| {
        let own = catalog.iter().filter(|setting| setting.scope == scope);
        (scope, own.collect::<Vec<&Setting>>())
    });

    // 1. Ako je na tom stroj sám od seba, s jeho skutočnou edíciou.
    let windows = ThisComputer.windows().unwrap();
    let mut lines = vec![format!("{windows:?}")];
    for item in plan(&ThisComputer, &catalog) {
        lines.push(match item.status {
            Status::Change(_) => format!("{}: zmenilo by sa", item.setting.id),
            Status::AlreadySet => format!("{}: už je nastavené", item.setting.id),
            Status::NotApplicable(reason) => format!("{}: NETÝKA SA: {reason}", item.setting.id),
            Status::Unknown(reason) => panic!("{}: {reason}", item.setting.id),
        });
    }
    message("notice", "Voľby na tomto stroji", &lines);

    // 2. Ťažšie východisko: vypnutý letný čas, bežiaca služba, ikona skrytá v okne Windows a vlastná
    //    zvuková schéma. Politiky a služby, ktoré už stroj má nastavené, by nebolo čo meniť, preto sa
    //    vrátia na začiatok; jedna politika má inú hodnotu a jedna služba beží.
    powershell(&[
        "-Command",
        "$ErrorActionPreference = 'Stop';
         tzutil /s 'Central Europe Standard Time_dstoff';
         label $env:SystemDrive 'Môj disk';
         foreach ($s in 'MapsBroker', 'RetailDemo', 'WalletService', 'Fax', 'AJRouter', 'icssvc', 'PhoneSvc', 'SmsRouter', 'XblGameSave', 'XblAuthManager', 'XboxNetApiSvc', 'XboxGipSvc') {
             if (Get-Service $s -ErrorAction SilentlyContinue) { Set-Service $s -StartupType Manual }
         }
         if (Get-Service PhoneSvc -ErrorAction SilentlyContinue) { Start-Service PhoneSvc -ErrorAction SilentlyContinue }
         foreach ($h in 'Disabled', 'DontShowUI') { Remove-ItemProperty 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\Windows Error Reporting' $h -ErrorAction SilentlyContinue }
         $data = 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection';
         New-Item $data -Force | Out-Null; Set-ItemProperty $data AllowTelemetry 3 -Type DWord;
         Set-Service RemoteRegistry -StartupType Automatic; Start-Service RemoteRegistry;
         foreach ($n in '19cbb8fa-5279-450e-9fac-8a3d5fedd0c1 12bbebe6-58d6-4636-95bb-3217ef867c1a 2', '2a737441-1930-4402-8d77-b2bebba308a3 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 1', '501a4d13-42af-4429-9fd1-a8218c268e20 ee12f906-d277-404b-b6da-e5fa1a576df5 2') {
             powercfg /setacvalueindex SCHEME_CURRENT $n.Split(' ')
         }
         $ikony = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons';
         foreach ($kluc in 'NewStartPanel', 'ClassicStartMenu') {
             New-Item $ikony\\$kluc -Force | Out-Null;
             Set-ItemProperty $ikony\\$kluc '{20D04FE0-3AEA-1069-A2D8-08002B30309D}' 1 -Type DWord
         }
         Set-Item HKCU:\\AppEvents\\Schemes 'Moja 0';
         Set-Item HKCU:\\AppEvents\\Schemes\\Apps\\.Default\\SystemHand\\.Current '%SystemRoot%\\moje.wav' -Type ExpandString;
         Set-ItemProperty HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Authentication\\LogonUI\\BootAnimation DisableStartupSound 0 -Type DWord",

    ]);
    let before = independent_state();

    // 3. Nastavenie; výsledok potvrdia nástroje Windows.
    let mut system = WithEdition(windows.edition.or(Some(Edition::Enterprise)));
    let path = std::env::temp_dir().join("zora-skuska-zaznam.json");
    let mut record = Record::default();
    let mut save = |record: &Record| record.save(&path);
    let mut lines = Vec::new();
    if windows.edition.is_none() {
        lines.push("Edíciu katalóg nepozná: skúšali sa iba volania Windows.".to_owned());
    }
    let mut errors = Vec::new();
    let results = parts.iter().flat_map(|(scope, all)| {
        let quiet = &mut |_: Progress<'_, _>| {};
        apply(&mut system, *scope, all, &mut record, &mut save, quiet)
    });
    for result in results.collect::<Vec<_>>() {
        let line = format!("{}: {:?}", result.setting.id, result.outcome);
        // Server nemá všetky služby ani aplikácie; voľba, ktorej nezostala žiadna, sa ho netýka.
        let absent = matches!(result.outcome, Outcome::NotApplicable(_))
            && windows.edition.is_none()
            && ["sluzby", "pozadie"].contains(&result.setting.group.as_str());
        if result.outcome != Outcome::Changed && !absent {
            errors.push(line.clone());
        }
        lines.push(line);
        lines.extend(result.left_out.iter().map(|r| format!("   vynechané: {r}")));
        let entry = record
            .entries
            .iter()
            .find(|entry| entry.setting == result.setting.id);
        for change in entry.iter().flat_map(|entry| &entry.changes) {
            let changes = words.describe(&change.place, &change.original, &change.applied);
            lines.extend(changes.into_iter().map(|line| format!("   {line}")));
        }
    }
    message("notice", "Nastavenie celého katalógu", &lines);
    let set = independent_state();
    for (name, wanted) in EXPECTED {
        let values: Vec<_> = set.iter().filter(|line| line.starts_with(name)).collect();
        if values.is_empty() || !values.iter().all(|v| v.ends_with(&format!("= {wanted}"))) {
            errors.push(format!("má byť {name} {wanted}, je {values:?}"));
        }
    }
    let goal = state_script(&["-Ciel"]);
    let goal = goal
        .iter()
        .filter(|l| l.starts_with("katalog ") || l.starts_with("pozadie "));
    let goal: Vec<_> = goal.collect();
    assert!(goal.len() > 40, "{goal:?}");
    for line in goal {
        // Služba, ktorú tento Windows nemá, sa vynechá.
        let missing = line.replace("Disabled Stopped", "nie je");
        if !set.contains(line) && !set.contains(&missing) {
            errors.push(format!("neplatí {line}"));
        }
    }

    // 4. Druhý beh nič nezmení.
    let mut second = Record::default();
    let results = parts.iter().flat_map(|(scope, all)| {
        let quiet = &mut |_: Progress<'_, _>| {};
        apply(
            &mut system,
            *scope,
            all,
            &mut second,
            &mut |_| Ok(()),
            quiet,
        )
    });
    for result in results.collect::<Vec<_>>() {
        let absent = matches!(result.outcome, Outcome::NotApplicable(_))
            && windows.edition.is_none()
            && ["sluzby", "pozadie"].contains(&result.setting.group.as_str());
        if result.outcome != Outcome::AlreadySet && !absent {
            errors.push(format!(
                "druhý beh, {}: {:?}",
                result.setting.id, result.outcome
            ));
        }
    }

    // 5. Vrátenie podľa záznamu z disku. Stav musí byť presne pôvodný.
    let saved = Record::read(File::open(&path).unwrap()).unwrap();
    assert_eq!(saved, record);
    for (scope, own) in &parts {
        for result in revert(&mut system, *scope, &catalog, &saved, &mut |_| {}) {
            let is_own = own.iter().any(|setting| setting.id == result.setting);
            let expected = match result.outcome {
                RevertOutcome::Restored => is_own,
                RevertOutcome::Rejected(_) => !is_own,
                _ => false,
            };
            if expected {
                continue;
            }
            errors.push(format!(
                "vrátenie, {}: {:?}",
                result.setting, result.outcome
            ));
        }
    }
    let after = independent_state();
    let lost = before.iter().filter(|line| !after.contains(line));
    errors.extend(lost.map(|line| format!("pred zmenou: {line}")));
    let new = after.iter().filter(|line| !before.contains(line));
    errors.extend(new.map(|line| format!("po vrátení: {line}")));

    std::fs::remove_file(&path).unwrap();
    if !errors.is_empty() {
        message("error", "Katalóg na skutočnom Windows", &errors);
        panic!("počet rozdielov: {}", errors.len());
    }
    let summary = format!(
        "nastavených a vrátených volieb: {}, zmenených miest: {}, porovnaných riadkov: {}",
        record.entries.len(),
        record
            .entries
            .iter()
            .map(|e| e.changes.len())
            .sum::<usize>(),
        before.len()
    );
    message("notice", "Stav po vrátení je presne pôvodný", &[summary]);
}

/// Spánok v sieti prepíše aj to, čo predtým nastavila voľba, s ktorou sa vylučuje. Oba behy sa potom
/// vrátia presne, od posledného.
#[test]
#[ignore = "mení napájanie"]
fn sleep_replaces_its_rival_and_both_are_reverted() {
    let _one = permitted();
    let mut catalog = embedded().unwrap().settings;
    catalog.retain(|setting| setting.group == "napajanie");
    let edition = ThisComputer.windows().unwrap().edition;
    let mut system = WithEdition(edition.or(Some(Edition::Enterprise)));
    let before = independent_state();
    let mut records = Vec::new();
    for id in ["pocitac.obrazovka-spanok", "pocitac.spanok-v-sieti"] {
        let setting = catalog.iter().find(|setting| setting.id == id).unwrap();
        let mut record = Record::default();
        let results = apply(
            &mut system,
            Scope::Computer,
            &[setting],
            &mut record,
            &mut |_| Ok(()),
            &mut |_| {},
        );
        assert!(
            results.iter().all(|r| r.outcome == Outcome::Changed),
            "{id}"
        );
        records.push(record);
    }
    let set = independent_state();
    for (name, wanted) in [("3c0bc021", 900), ("29f6c1db", 3600), ("7bc4a2f9", 120)] {
        let name = format!("siet {name}");
        let values: Vec<_> = set.iter().filter(|line| line.starts_with(&name)).collect();
        let wanted = format!("= {wanted}");
        assert!(!values.is_empty(), "{name}");
        assert!(values.iter().all(|v| v.ends_with(&wanted)), "{values:?}");
    }
    for record in records.iter().rev() {
        let results = revert(&mut system, Scope::Computer, &catalog, record, &mut |_| {});
        assert!(results.iter().all(|r| r.outcome == RevertOutcome::Restored));
    }
    assert_eq!(independent_state(), before);
}

/// Zvuk sa zapíše iba do kľúča, ktorý už existuje, a s pôvodným typom.
#[test]
#[ignore = "mení zvuky"]
fn sounds_never_create_a_key() {
    let _one = permitted();
    let before = independent_state();
    let State::Sounds(original) = found(&Place::Sounds) else {
        panic!("zvuky sú iného druhu");
    };
    let only = |program: &str, event: &str, scheme| {
        let sound = RegistryData::ExpandString(r"%SystemRoot%\skuska.wav".to_owned());
        let events = [(event.to_owned(), sound)].into();
        State::Sounds(Sounds {
            scheme,
            programs: [(program.to_owned(), events)].into(),
        })
    };
    for (program, event) in [("ZoraNieJe", "SystemHand"), (".Default", "ZoraNieJe")] {
        let new = only(program, event, None);
        assert!(ThisComputer.write(&Place::Sounds, &new).is_err());
        assert_eq!(independent_state(), before);
    }
    let write = |state: &State| ThisComputer.write(&Place::Sounds, state);
    write(&only(".Default", "SystemHand", None)).unwrap();
    let State::Sounds(now) = found(&Place::Sounds) else {
        panic!("zvuky sú iného druhu");
    };
    assert_eq!(now.scheme, None);
    let sound = &now.programs[".Default"]["SystemHand"];
    assert!(matches!(sound, RegistryData::ExpandString(text) if text.ends_with("skuska.wav")));
    write(&State::Sounds(original)).unwrap();
    assert_eq!(independent_state(), before);
}
