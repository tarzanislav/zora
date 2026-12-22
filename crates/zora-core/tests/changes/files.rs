//! Záznam vrátenia na disku.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use zora_core::record::Record;

use crate::memory::Memory;
use crate::{find, outcome, real_catalog};

/// Prázdny priečinok iba pre jednu skúšku; na konci sa zmaže.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn files(&self) -> Vec<String> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn load(path: &Path) -> Result<Record, String> {
    Record::read(File::open(path).map_err(|error| error.to_string())?)
}

fn record() -> Record {
    let catalog = real_catalog();
    let setting = find(&catalog, "pocitac.edge-na-pozadi");
    outcome(&mut Memory::new(vec![]), setting).1
}

#[test]
fn saved_record_is_read_back_and_replaces_the_old_one() {
    let folder = Folder::new("zaznam");
    let path = folder.0.join("zaznam.json");
    Record::default().save(&path).unwrap();
    record().save(&path).unwrap();
    assert_eq!(load(&path).unwrap(), record());
    assert_eq!(folder.files(), ["zaznam.json"]);
}

#[test]
fn leftover_after_a_crash_does_not_matter() {
    let folder = Folder::new("zvysok");
    let path = folder.0.join("zaznam.json");
    record().save(&path).unwrap();
    // Pád uprostred zápisu nechá polovičný dočasný súbor, starý záznam ostáva celý.
    fs::write(folder.0.join("zaznam.json.tmp"), "{ \"format\"").unwrap();
    assert_eq!(load(&path).unwrap(), record());
    Record::default().save(&path).unwrap();
    assert_eq!(load(&path).unwrap(), Record::default());
    assert_eq!(folder.files(), ["zaznam.json"]);
}

#[test]
fn failed_save_is_reported_and_leaves_nothing_behind() {
    let folder = Folder::new("neuspech");
    let path = folder.0.join("zaznam.json");
    // Na mieste záznamu je priečinok, ktorý sa súborom nahradiť nedá.
    fs::create_dir(&path).unwrap();
    let error = record().save(&path).unwrap_err();
    assert!(error.contains("nedá uložiť"), "{error}");
    assert_eq!(folder.files(), ["zaznam.json"]);
}

#[test]
fn huge_broken_or_missing_file_is_refused() {
    let folder = Folder::new("velky");
    let path = folder.0.join("zaznam.json");
    assert!(load(&path).is_err());
    fs::write(&path, " ".repeat(5 * 1024 * 1024)).unwrap();
    let error = load(&path).unwrap_err();
    assert!(error.contains("priveľký"), "{error}");
    fs::write(&path, [0xFF, 0xFE, 0x00]).unwrap();
    assert!(load(&path).is_err());
}
