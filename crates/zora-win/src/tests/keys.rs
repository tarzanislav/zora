//! Ochrana tajných kľúčov na skutočnom Windows: vzory noriem, zmeny a práva súboru.

use std::fs;

use crate::files::open_folder;
use crate::keys::{TAG, create_private, derive, protect, random, seal, unprotect, unseal};
use crate::process::account_sid;
use crate::security::describe;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// RFC 7914, kapitola 11: prvých 32 bajtov PBKDF2-HMAC-SHA-256.
#[test]
fn key_from_a_password_matches_the_standard() {
    for (password, salt, rounds, expected) in [
        (
            "passwd",
            "salt",
            1,
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc",
        ),
        (
            "Password",
            "NaCl",
            80_000,
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56",
        ),
    ] {
        let key = derive(password.as_bytes(), salt.as_bytes(), rounds).unwrap();
        assert_eq!(hex(&key), expected);
    }
}

/// Opis režimu GCM od jeho autorov, príklady 13 a 14 (AES-256).
#[test]
fn cipher_matches_the_standard_and_finds_every_change() {
    assert_eq!(
        hex(&seal(&[0; 32], &[0; 12], b"", b"").unwrap()),
        "530f8afbc74536b9a963b4f1c4cb738b"
    );
    assert_eq!(
        hex(&seal(&[0; 32], &[0; 12], b"", &[0; 16]).unwrap()),
        "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"
    );
    let (key, nonce) = ([7; 32], [9; 12]);
    let (head, data) = (b"hlavicka", b"tajne udaje");
    let sealed = seal(&key, &nonce, head, data).unwrap();
    assert_eq!(sealed.len(), data.len() + TAG);
    assert_eq!(unseal(&key, &nonce, head, &sealed).unwrap(), data);
    for index in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[index] ^= 1;
        assert!(unseal(&key, &nonce, head, &changed).is_err(), "{index}");
        assert!(unseal(&key, &nonce, head, &sealed[..index]).is_err());
    }
    assert!(unseal(&[8; 32], &nonce, head, &sealed).is_err());
    assert!(unseal(&key, &[8; 12], head, &sealed).is_err());
    assert!(unseal(&key, &nonce, b"hlavickb", &sealed).is_err());
}

#[test]
fn only_windows_opens_what_it_protected() {
    let secret = b"celkom tajny obsah";
    let protected = protect(secret).unwrap();
    let inside = |bytes: &[u8]| bytes.windows(6).any(|part| secret.starts_with(part));
    assert!(!inside(&protected));
    assert_eq!(unprotect(&protected).unwrap(), secret);
    for index in [0, protected.len() / 2, protected.len() - 1] {
        let mut changed = protected.clone();
        changed[index] ^= 1;
        assert!(unprotect(&changed).is_err(), "{index}");
    }
    assert!(unprotect(b"").is_err());
}

#[test]
fn random_bytes_differ() {
    let (mut one, mut other) = ([0; 48], [0; 48]);
    random(&mut one).unwrap();
    random(&mut other).unwrap();
    assert!(one != other && one != [0; 48]);
}

#[test]
fn private_file_belongs_only_to_this_account() {
    let path = std::env::temp_dir().join(format!("zora-sukromny-{}", std::process::id()));
    let _ = fs::remove_file(&path);
    drop(create_private(&path).unwrap());
    let account = account_sid().unwrap();
    // Zabudované konto správcu má v opise práv skratku.
    let account = if account.ends_with("-500") {
        "LA"
    } else {
        &account
    };
    let rights = describe(&open_folder(&path).unwrap()).unwrap();
    assert_eq!(rights, format!("O:{account}D:P(A;;FA;;;{account})"));
    // Existujúci súbor sa neotvorí ani neprepíše.
    fs::write(&path, "obsah").unwrap();
    assert!(create_private(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"obsah");
    fs::remove_file(&path).unwrap();
}
