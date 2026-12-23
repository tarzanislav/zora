//! Stránka s vydaniami v pamäti; používajú ju aj skúšky okna.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use zora_core::signed::{Crypto, Digest, PublicKey, Signature};
use zora_core::system::SystemError;
use zora_update::{GoOn, World};

#[path = "../../../zora-core/tests/parts/toy.rs"]
pub mod toy;

use toy::{Toy, line, mix, text};

/// Obsah vydaného programu.
pub const PROGRAM: &[u8] = b"obsah novej ZORY";

/// Server s vydaniami a disk, na ktorom sa dá niečo pokaziť.
#[derive(Default)]
pub struct Net {
    pub files: RefCell<BTreeMap<String, Vec<u8>>>,
    /// Čo si ZORA vypýtala.
    pub asked: RefCell<Vec<String>>,
    /// Server tvrdí, že poslal celý súbor, hoci nie.
    pub lies: Cell<bool>,
    /// Súbor niekto vymení hneď po premenovaní.
    pub swapped: Cell<bool>,
}

impl Crypto for Net {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        Toy.sha256(data)
    }

    fn verify(&self, key: &PublicKey, m: &Digest, s: &Signature) -> Result<bool, SystemError> {
        Toy.verify(key, m, s)
    }
}

impl Net {
    pub fn put(&self, path: &str, content: &[u8]) {
        let mut files = self.files.borrow_mut();
        files.insert(path.to_owned(), content.to_owned());
    }

    /// Zverejní zoznam podpísaný týmto kľúčom.
    pub fn publish(&self, key: &PublicKey, list: &str) {
        self.put("latest/download/zora-vydanie.json", list.as_bytes());
        let signature = line(key, list.as_bytes());
        self.put("latest/download/zora-vydanie.podpis", signature.as_bytes());
    }

    /// Zverejní celé vydanie.
    pub fn release(&self, key: &PublicKey, version: &str) {
        self.publish(key, &list(version));
        self.put(&format!("download/v{version}/Zora.exe"), PROGRAM);
    }

    fn get(&self, path: &str, go_on: GoOn<'_>) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(path.to_owned());
        if !go_on() {
            return Err("sťahovanie niekto zrušil".to_owned());
        }
        let files = self.files.borrow();
        files
            .get(path)
            .cloned()
            .ok_or("server neodpovedá".to_owned())
    }
}

impl World for Net {
    fn small(&self, path: &str, max: usize, go_on: GoOn<'_>) -> Result<Vec<u8>, String> {
        let content = self.get(path, go_on)?;
        if content.len() > max {
            return Err("server poslal priveľa".to_owned());
        }
        Ok(content)
    }

    fn large(&self, path: &str, size: u64, out: &mut File, go_on: GoOn<'_>) -> Result<(), String> {
        let content = self.get(path, go_on)?;
        let sent = &content[..content.len().min(size as usize)];
        out.write_all(sent).unwrap();
        if content.len() as u64 == size || self.lies.get() {
            Ok(())
        } else {
            Err("server má súbor inej dĺžky".to_owned())
        }
    }

    fn create(&self, path: &Path) -> io::Result<File> {
        File::create_new(path)
    }

    fn hold(&self, path: &Path) -> io::Result<File> {
        File::open(path)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> Result<(), String> {
        assert!(!to.exists());
        // Názov programu dostane iba súbor, ktorý sa už overil.
        assert_eq!(fs::read(from).unwrap(), PROGRAM);
        fs::rename(from, to).unwrap();
        if self.swapped.get() {
            fs::write(to, "podvrh").unwrap();
        }
        Ok(())
    }
}

/// Zoznam vydania pre tento druh procesora.
pub fn list(version: &str) -> String {
    format!(
        r#"{{ "format": 1, "druh": "zora-vydanie", "vydane": "2026-12-23", "verzia": "{version}",
        "subory": [ {{ "nazov": "Zora.exe", "architektura": "x64", "velkost": {}, "sha256": "{}" }} ] }}"#,
        PROGRAM.len(),
        text(&mix(PROGRAM))
    )
}
