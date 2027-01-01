//! Odtlačky, ktoré počíta Windows, proti vzorom normy.

use std::io::Read;

use zora_core::signed::Digests;

use crate::hash::Cng;

fn sha256(mut data: impl Read) -> (u64, String) {
    let (size, digest) = Cng.sha256(&mut data).unwrap();
    (size, digest.to_string())
}

#[test]
fn known_digests() {
    let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let million = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
    assert_eq!(sha256(&b""[..]), (0, empty.to_owned()));
    assert_eq!(sha256(&b"abc"[..]), (3, abc.to_owned()));
    assert_eq!(sha256(b"a".chain(&b"bc"[..])), (3, abc.to_owned()));
    // Viac, než sa zmestí do jednej časti.
    let long = std::io::repeat(b'a').take(1_000_000);
    assert_eq!(sha256(long), (1_000_000, million.to_owned()));
}
