//! Skúšobné údaje sa skladajú za behu z častí, aby kontrola pri prehľadávaní repozitára
//! nehlásila vlastné skúšky.

use super::*;

/// Opačná lomka.
const B: &str = "\\";

fn found(line: &str, kind: Kind) -> Vec<What> {
    scan(line, kind).into_iter().map(|hit| hit.what).collect()
}

#[track_caller]
fn caught(what: What, parts: &[&str]) {
    let line = parts.concat();
    assert!(found(&line, Kind::Text).contains(&what), "{line}");
}

#[track_caller]
fn clean(parts: &[&str]) {
    let line = parts.concat();
    assert_eq!(found(&line, Kind::Text), [], "{line}");
}

#[test]
fn ipv4_is_caught() {
    for address in [
        ["10.", "0.0.5"],
        ["192.", "168.1.20"],
        ["172.", "16.4.4"],
        ["169.", "254.7.7"],
        ["8.", "8.8.8"],
        ["1.", "2.3.4"],
        ["255.", "255.255.0"],
    ] {
        let address = address.concat();
        caught(What::Ipv4, &[&address]);
        caught(What::Ipv4, &["server je ", &address, "."]);
        caught(What::Ipv4, &["http://", &address, ":8080/a"]);
        caught(What::Ipv4, &["IP", &address, "/24"]);
    }
    // súkromná adresa sa hlási aj pri slove verzia
    caught(What::Ipv4, &["verzia servera 10.", "0.0.5"]);
    assert_eq!(scan(&["na 10.", "0.0.5"].concat(), Kind::Text)[0].column, 4);
}

#[test]
fn harmless_ipv4_and_versions_pass() {
    clean(&["127.0.0.1 0.0.0.0 192.0.2.7 198.51.100.7 203.0.113.7"]);
    clean(&["tauri 2.13.1, zostava 10.0.22631.4317, čas 12.30, bod 1.2.3"]);
    clean(&["version = \"1.", "2.3.4\""]);
    clean(&["verzia 1.", "2.3.4 knižnice"]);
    clean(&["v1.", "2.3.4 a balik-1.", "2.3.4.zip"]);
    clean(&["oid 1.3.6.1.4.1 a 1.2.3.4.5"]);
    clean(&["999.1.1.1 a 256.1.1.1"]);
}

#[test]
fn cargo_lock_numbers_pass_but_people_do_not() {
    let version = ["version = \"10.", "0.0.5\""].concat();
    assert_eq!(found(&version, Kind::Lock), []);
    let email = ["clovek", "@", "vymyslene.sk"].concat();
    assert_eq!(found(&email, Kind::Lock), [What::Email]);
}

#[test]
fn ipv6_is_caught() {
    for address in [
        ["fe80", "::1c2d:3e4f"],
        ["2a02", ":ab8:1:2:3:4:5:6"],
        ["fd12", ":3456:789a::1"],
    ] {
        let address = address.concat();
        caught(What::Ipv6, &[&address]);
        caught(What::Ipv6, &["adresa:", &address, "."]);
        caught(What::Ipv6, &["[", &address, "]:443"]);
        caught(What::Ipv6, &[&address, "%eth0"]);
        caught(What::Ipv6, &["na ", &address, ": nič"]);
    }
}

#[test]
fn harmless_ipv6_and_code_pass() {
    clean(&["::1 :: 2001:db8::5 3fff::1"]);
    clean(&["std::fs a::b abc::def x[1::2] 12:34:56 core::fmt::Debug"]);
}

#[test]
fn mac_is_caught() {
    caught(What::Mac, &["3c:52", ":82:a1:b2:c3"]);
    caught(What::Mac, &["MAC:3C-52", "-82-A1-B2-C3,"]);
    caught(What::Mac, &["3c52", ".82a1.b2c3"]);
    caught(What::Mac, &["karta 00:11", ":22:33:44:55"]);
}

#[test]
fn harmless_mac_like_text_passes() {
    clean(&["00:00:5e:00:53:01 00:00:00:00:00:00 ff-ff-ff-ff-ff-ff"]);
    clean(&["guid 00000000-0000-0000-0000-000000000001, dátum 2026-12-21"]);
    // odtlačok kľúča má viac dvojíc než adresa
    clean(&["3c:52:82", ":a1:b2:c3:d4:e5"]);
}

#[test]
fn email_is_caught() {
    caught(What::Email, &["clovek", "@", "vymyslene.sk"]);
    caught(
        What::Email,
        &["<meno.priezvisko+x", "@", "posta.vymyslene.sk>"],
    );
    caught(What::Email, &["mailto:info", "@", "príklad.sk."]);
    // slovo noreply v mene cudzej schránky nestačí
    caught(What::Email, &["noreply.jano", "@", "vymyslene.sk"]);
    caught(What::Email, &["a", "@", "example.vymyslene.sk"]);
}

#[test]
fn harmless_email_like_text_passes() {
    clean(&["noreply@anthropic.com 123+meno@users.noreply.github.com"]);
    clean(&["spravca@example.com a spravca@siet.example.org a x@vymyslene.example"]);
    clean(&["uses: actions/checkout@3d3c42e5 # v7.0.1, cargo-deny@0.22.3"]);
    clean(&["128x128@2x.png a git@github.com:tarzanislav/zora.git"]);
}

#[test]
fn network_path_is_caught() {
    caught(What::NetworkPath, &[B, B, "pocitadlo", B, "programy"]);
    caught(
        What::NetworkPath,
        &["\"", B, B, B, B, "pocitadlo", B, B, "programy\""],
    );
    caught(What::NetworkPath, &["z ", B, B, "server", B, "ine"]);
    caught(
        What::NetworkPath,
        &[B, B, "?", B, "UNC", B, "pocitadlo", B, "x"],
    );
    caught(What::NetworkPath, &["smb:", "//pocitadlo/programy"]);
    caught(What::NetworkPath, &["file:", "//pocitadlo/programy"]);
}

#[test]
fn harmless_backslashes_pass() {
    clean(&[r"\\server\adresar. Aj \\server\adresar a \\SERVER\Adresar\zora"]);
    clean(&[r#""\\\\server\\adresar""#]);
    clean(&[r"\\.\pipe\zora \\?\C:\Windows smb://server/adresar file:///tmp"]);
    clean(&[r#""SOFTWARE\\Policies\\Microsoft" "\\n" '\\'"#]);
    clean(&[r"SOFTWARE\Policies\Microsoft"]);
}

#[test]
fn user_folder_is_caught() {
    caught(What::UserPath, &["C:", B, "Users", B, "niekto"]);
    caught(
        What::UserPath,
        &["c:", B, B, "users", B, B, "Niekto", B, B, "Desktop"],
    );
    caught(What::UserPath, &["C:/", "Users/", "Žofka/Desktop"]);
    caught(What::UserPath, &["%SystemDrive%", B, "Users", B, "niekto"]);
    // meno, ktoré sa na povolené iba podobá
    caught(What::UserPath, &["C:", B, "Users", B, "defaultuser0"]);
}

#[test]
fn developer_path_is_caught() {
    caught(What::DeveloperPath, &["E:", B, "PROJEKTY", B, "zora"]);
    caught(What::DeveloperPath, &["\"d:", B, B, "praca\""]);
    caught(What::DeveloperPath, &["/", "home/", "niekto/zora"]);
}

#[test]
fn harmless_paths_pass() {
    clean(&[r"C:\Users\Public\Desktop C:\Users\Default\NTUSER.DAT C:/Users/Public"]);
    clean(&[r"C:\ProgramData\Zora %USERPROFILE%\Desktop C:\Users\<meno> C:\Users\"]);
    clean(&["https://learn.microsoft.com/en-us/home/windows https://x.org/users/a"]);
}

#[test]
fn secret_is_caught() {
    caught(What::Secret, &["hes", "lo = \"Tajne\""]);
    caught(What::Secret, &["\"pass", "word\": \"abcd\""]);
    caught(What::Secret, &["WIFI_PASS", "WORD=modra2026"]);
    caught(What::Secret, &["\"DefaultPass", "word\"=\"Tajne\""]);
    caught(What::Secret, &["API_KEY", "='abcdef'"]);
    caught(What::Secret, &["gh", "p_", &"a1B2".repeat(9)]);
    caught(What::Secret, &["AK", "IA", &"ABCD".repeat(4)]);
    caught(
        What::Secret,
        &["https://meno:", "tajne", "@", "example.com/a"],
    );
    caught(What::Secret, &["<keyMat", "erial>tajne</keyMat", "erial>"]);
    let code = ["let pass", "word = \"Tajne\";"].concat();
    assert_eq!(found(&code, Kind::Code), [What::Secret]);
}

#[test]
fn harmless_talk_about_passwords_passes() {
    clean(&["Heslo projektu: kvalitne, originálne a bezpečne"]);
    clean(&["heslo: žiadne, pýta sa pri behu; password: <heslo> token: ${{ github.token }}"]);
    clean(&["publicKeyToken=\"6595b64144ccf1df\""]);
    clean(&["\"heslo\": \"\" a \"heslo\": \"Zadajte heslo k jednotke\""]);
    assert_eq!(
        found("fn a(token: Sha256Digest, secret: [u8; 32])", Kind::Code),
        []
    );
}

#[test]
fn private_key_is_caught() {
    for kind in ["", "RSA ", "OPENSSH ", "ENCRYPTED "] {
        caught(
            What::PrivateKey,
            &["-----", "BEGIN ", kind, "PRIV", "ATE KEY-----"],
        );
    }
    caught(
        What::PrivateKey,
        &["untrusted ", "comment: minisign encrypted secret", " key"],
    );
    clean(&["-----BEGIN PUBLIC KEY-----"]);
}
