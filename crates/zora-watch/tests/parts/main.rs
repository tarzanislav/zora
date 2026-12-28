//! Skúšky Dohľadu na napodobnenom Windows: čistenie, udalosti, snímky, pôvod zmien, stropy a celý beh.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod clean;
mod events;
mod files;
mod marks;
mod whole;

use std::fs;
use std::path::PathBuf;

/// Priečinok, ktorý po skúške zmizne.
pub struct TestFolder(pub PathBuf);

impl TestFolder {
    /// Prázdny priečinok s týmto názvom.
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-dohlad-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
