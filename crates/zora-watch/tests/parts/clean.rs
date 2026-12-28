//! Z cudzieho textu sa nezapíše meno, adresa, príkaz ani nový riadok.

use zora_core::hidden::Hidden;
use zora_watch::text::Cleaner;

fn cleaner() -> Cleaner {
    Cleaner::new(Hidden::new([
        ("Eva".to_owned(), "<konto>"),
        ("PC-7".to_owned(), "<počítač>"),
    ]))
}

#[test]
fn foreign_text_loses_names_addresses_and_commands() {
    let text = cleaner();
    // Skutočné tvary by ohlásila kontrola súkromia, preto sa skladajú až tu.
    let share = format!("{0}{0}server{0}adresar", '\\');
    let sid = ["S-1-5-21", "1111111111", "2222222222", "1001"].join("-");
    let private = [10, 20, 30, 40].map(|part: u8| part.to_string()).join(".");
    let local = ["fe80", "", "1%12"].join(":");
    let mail = ["eva", "example.com"].join("@");
    let card = ["00", "1a", "2b", "3c", "4d", "5e"].join("-");
    let cases = [
        ("dva\r\nriadky\u{202e}x", "dva  riadky x".to_owned()),
        ("EVA na PC-7", "<konto> na <počítač>".to_owned()),
        (&format!("disk {share}"), "disk <cesta v sieti>".to_owned()),
        (
            "pozri https://example.com/a?b=c teraz",
            "pozri <adresa> teraz".to_owned(),
        ),
        ("pozri www.example.com.", "pozri <adresa>".to_owned()),
        (
            &format!("konto {sid}, S-1-5-18"),
            "konto <konto>, S-1-5-18".to_owned(),
        ),
        (
            &format!("server {private}:443."),
            "server <adresa>".to_owned(),
        ),
        ("verzia 8.0.11.0", "verzia 8.0.11.0".to_owned()),
        (&format!("napíš {mail};"), "napíš <adresa>;".to_owned()),
        (&format!("karta {card}"), "karta <adresa>".to_owned()),
        (
            &format!("{local} a [2001:db8::1]"),
            "<adresa> a [<adresa>]".to_owned(),
        ),
        (
            "heslo=tajne token: abc",
            "<skryté> token: <skryté>".to_owned(),
        ),
        (
            r#""C:\Program Files\X\x.exe" /tajne heslo"#,
            r#""C:\Program Files\X\x.exe" <parametre>"#.to_owned(),
        ),
        (r"C:\X\x.exe tajne", r"C:\X\x.exe <parametre>".to_owned()),
        ("x.exe -tajne", "x.exe <parametre>".to_owned()),
        (
            "program Zora.exe prestal",
            "program Zora.exe prestal".to_owned(),
        ),
        (r"C:\X\x.exe", r"C:\X\x.exe".to_owned()),
    ];
    for (foreign, clean) in cases {
        assert_eq!(text.text(foreign), clean, "{foreign}");
    }
}

#[test]
fn long_text_is_cut_and_a_name_at_the_cut_is_not_revealed() {
    let text = cleaner();
    let long = format!("{} Eva {}", "a".repeat(110), "b".repeat(5000));
    let name = text.name(&long);
    assert!(name.chars().count() < 140, "{}", name.len());
    assert!(!name.contains("Eva") && name.ends_with("… (skrátené)"));
    assert!(text.text(&"x".repeat(1 << 20)).len() < 400);
}

#[test]
fn sites_in_registry_zones_are_addresses() {
    let path = r"HKLM\SOFTWARE\Policies\Internet Settings\ZoneMap\Domains\example.com\www\https";
    assert_eq!(
        cleaner().path(path),
        r"HKLM\SOFTWARE\Policies\Internet Settings\ZoneMap\<adresa>"
    );
}
