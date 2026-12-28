//! Udalosti Windows: hlavička, vybrané polia podľa názvu aj poradia a to, čo sa zapísať nesmie.

use zora_core::hidden::Hidden;
use zora_watch::events::{CHANNELS, Event};
use zora_watch::output::{parse_utc, utc};
use zora_watch::text::Cleaner;

fn xml(source: &str, number: u32, level: u8, rest: &str) -> String {
    format!(
        "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
         <Provider Name='{source}' Guid='{{00000000-0000-0000-0000-000000000000}}' EventSourceName='x'/>\
         <EventID Qualifiers='16384'>{number}</EventID><Version>0</Version><Level>{level}</Level>\
         <TimeCreated SystemTime='2026-12-28T15:36:05.1234567Z'/><EventRecordID>42</EventRecordID>\
         <Computer>PC-7</Computer><Security UserID='S-1-5-18'/></System>{rest}</Event>"
    )
}

fn describe(source: &str, number: u32, rest: &str) -> String {
    let text = Cleaner::new(Hidden::new([("PC-7".to_owned(), "<počítač>")]));
    let event = Event::parse(&xml(source, number, 2, rest)).unwrap();
    event.describe(&text)
}

#[test]
fn header_is_read_and_time_survives_both_ways() {
    let event = Event::parse(&xml("Service Control Manager", 7040, 4, "")).unwrap();
    assert_eq!((event.record, event.number, event.level), (42, 7040, 4));
    assert_eq!(utc(event.time), "2026-12-28 15:36:05.123");
    assert!(event.is_vital());
    for (text, time) in [
        ("1970-01-01T00:00:00Z", 0),
        ("2000-02-29T00:00:00.5Z", 951_782_400_500),
        ("2026-03-01T23:59:59.999999Z", 1_772_409_599_999),
    ] {
        assert_eq!(parse_utc(text), Some(time), "{text}");
        assert_eq!(utc(time).replace(' ', "T")[..19], text[..19]);
    }
    for bad in [
        "",
        "2026-13-01T00:00:00Z",
        "2026-01-01",
        "x-1-1T0:0:0Z",
        "2026-01-01T25:00:00Z",
    ] {
        assert_eq!(parse_utc(bad), None, "{bad}");
    }
}

#[test]
fn chosen_fields_are_shown_by_name_and_by_order() {
    let named = "<EventData><Data Name='param1'>Zaraďovač &amp; tlač</Data><Data Name='param2'>ručne</Data>\
                 <Data Name='param3'>zakázané</Data><Data Name='param4'>Spooler</Data></EventData>";
    assert_eq!(
        describe("Service Control Manager", 7040, named),
        "Service Control Manager 7040: zmenil sa spôsob spúšťania služby – služba: Zaraďovač & tlač, z: \
         ručne, na: zakázané, názov: Spooler [SYSTEM]"
    );
    let unnamed = "<EventData><Data>7-Zip</Data><Data>24.09</Data><Data>1033</Data><Data>0</Data>\
                   <Data>tajné</Data></EventData>";
    assert_eq!(
        describe("MsiInstaller", 1033, unnamed),
        "MsiInstaller 1033: Windows Installer nainštaloval – program: 7-Zip, verzia: 24.09, výsledok: 0 \
         [SYSTEM]"
    );
    let other = "<UserData><CbsPackageChangeState xmlns='x'><PackageIdentifier>KB1</PackageIdentifier>\
                 <ErrorCode>0x0</ErrorCode></CbsPackageChangeState></UserData>";
    assert_eq!(
        describe("Microsoft-Windows-Servicing", 2, other),
        "Servicing 2: súčasť Windows sa zmenila – balík: KB1, kód: 0x0 [SYSTEM]"
    );
}

/// Príkaz novej služby je v udalosti tiež, do riadka však nepatrí ani on, ani neznáme polia.
#[test]
fn command_of_a_service_and_unknown_fields_are_left_out() {
    let service = "<EventData><Data Name='ServiceName'>Pomoc</Data>\
                   <Data Name='ImagePath'>C:\\x.exe /heslo tajne</Data>\
                   <Data Name='ServiceType'>user mode service</Data><Data Name='StartType'>auto start</Data>\
                   <Data Name='AccountName'>PC-7\\eva</Data></EventData>";
    let line = describe("Service Control Manager", 7045, service);
    assert!(
        line.contains("pribudla služba – služba: Pomoc") && line.contains("auto start"),
        "{line}"
    );
    assert!(
        !line.contains("tajne") && !line.contains("x.exe") && !line.contains("eva"),
        "{line}"
    );
    assert_eq!(
        describe(
            "Neznámy zdroj PC-7",
            5,
            "<EventData><Data>tajné</Data></EventData>"
        ),
        "Neznámy zdroj <počítač> 5 [SYSTEM]"
    );
}

#[test]
fn damaged_events_are_skipped() {
    let good = xml("X", 1, 4, "");
    for end in 0..good.len() - "</System></Event>".len() {
        if good.is_char_boundary(end) {
            assert_eq!(Event::parse(&good[..end]), None);
        }
    }
    for bad in [
        "",
        "<System></System>",
        "<System><EventID>x</EventID></System>",
    ] {
        assert_eq!(Event::parse(bad), None);
    }
    // Neukončené polia udalosť nezahodia.
    assert!(
        Event::parse(&xml(
            "X",
            1,
            4,
            "<EventData><Data Name='a>b</Data></EventData>"
        ))
        .is_some()
    );
}

#[test]
fn every_log_has_one_question_that_windows_can_take() {
    for channel in &CHANNELS {
        let question = channel.question();
        assert!(
            question == "*" || question.matches(" or ").count() < 20,
            "{question}"
        );
        assert_eq!(
            CHANNELS
                .iter()
                .filter(|other| other.name == channel.name)
                .count(),
            1
        );
    }
}
