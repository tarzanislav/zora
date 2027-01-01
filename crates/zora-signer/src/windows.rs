//! Windows na počítači vlastníka.

use std::io::Write;
use std::path::{Component, Path, Prefix};

use zora_core::secret::Secret;
use zora_sign::zotri;
use zora_win::{console, keys};

use crate::{Hidden, System};

/// Tento počítač.
#[derive(Debug, Clone, Copy)]
pub struct ThisComputer;

fn text(error: impl ToString) -> String {
    error.to_string()
}

/// Kľúč šifry v podobe, akú chce Windows. Po použití sa prepíše.
fn with_key<T>(
    key: &Hidden,
    act: impl FnOnce(&[u8; 32]) -> Result<T, String>,
) -> Result<T, String> {
    let wrong = |_| "kľúč šifry má inú dĺžku".to_owned();
    let mut key: [u8; 32] = key.bytes().try_into().map_err(wrong)?;
    let result = act(&key);
    zotri(&mut key);
    result
}

impl System for ThisComputer {
    fn random(&self, bytes: &mut [u8]) -> Result<(), String> {
        keys::random(bytes).map_err(text)
    }

    fn protect(&self, data: &Hidden) -> Result<Vec<u8>, String> {
        keys::protect(data.bytes()).map_err(text)
    }

    fn unprotect(&self, data: &[u8]) -> Result<Hidden, String> {
        keys::unprotect(data).map(Hidden::new).map_err(text)
    }

    fn derive(&self, password: &Hidden, salt: &[u8], rounds: u32) -> Result<Hidden, String> {
        let mut key = keys::derive(password.bytes(), salt, rounds).map_err(text)?;
        let hidden = Hidden::new(key.to_vec());
        zotri(&mut key);
        Ok(hidden)
    }

    fn seal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        data: &Hidden,
    ) -> Result<Vec<u8>, String> {
        with_key(key, |key| {
            keys::seal(key, nonce, head, data.bytes()).map_err(text)
        })
    }

    fn unseal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        sealed: &[u8],
    ) -> Result<Hidden, String> {
        with_key(key, |key| {
            keys::unseal(key, nonce, head, sealed)
                .map(Hidden::new)
                .map_err(text)
        })
    }

    fn create_private(&self, path: &Path, content: &[u8]) -> Result<(), String> {
        let mut file = keys::create_private(path).map_err(text)?;
        file.write_all(content)
            .and_then(|()| file.sync_all())
            .map_err(text)
    }

    fn same_disk(&self, one: &Path, other: &Path) -> Result<bool, String> {
        // Skutočná cesta prezradí aj písmeno, ktoré iba zastupuje priečinok na inom disku.
        let disk = |path: &Path| {
            let real = path
                .canonicalize()
                .map_err(|error| format!("{}: {error}", path.display()))?;
            match real.components().next() {
                Some(Component::Prefix(prefix)) => Ok(match prefix.kind() {
                    Prefix::VerbatimDisk(letter) | Prefix::Disk(letter) => {
                        char::from(letter.to_ascii_uppercase()).to_string()
                    }
                    _ => prefix.as_os_str().to_string_lossy().to_lowercase(),
                }),
                _ => Err(format!("{}: nedá sa zistiť disk", path.display())),
            }
        };
        Ok(disk(one)? == disk(other)?)
    }

    fn password(&self, question: &str) -> Result<Secret, String> {
        eprint!("{question}");
        console::read_secret()
    }
}
