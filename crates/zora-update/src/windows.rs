//! Sieť a súbory cez Windows.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, Instant};

use zora_core::signed::{Crypto, Digest, PublicKey, Signature};
use zora_core::system::SystemError;
use zora_win::diagnostics::keep_own;
use zora_win::signature::Cng;
use zora_win::{download, files};

use crate::{GoOn, World, address};

/// Najdlhší čas na jeden malý súbor. Bez neho by ho server vedel posielať po bajte celé hodiny.
const PATIENCE: Duration = Duration::from_secs(30);

/// Tento počítač a adresa, ktorú má program napevno.
#[derive(Debug, Clone, Copy)]
pub struct ThisWorld;

fn place(path: &str) -> Result<(&'static str, String), String> {
    let (host, start) = address().ok_or("adresa vydaní nie je https")?;
    Ok((host, format!("{start}/{path}")))
}

impl Crypto for ThisWorld {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        Cng.sha256(data)
    }

    fn verify(
        &self,
        key: &PublicKey,
        message: &Digest,
        signature: &Signature,
    ) -> Result<bool, SystemError> {
        Cng.verify(key, message, signature)
    }
}

impl World for ThisWorld {
    fn small(&self, path: &str, max: usize, go_on: GoOn<'_>) -> Result<Vec<u8>, String> {
        let (host, path) = place(path)?;
        let start = Instant::now();
        let mut progress = |_| go_on() && start.elapsed() < PATIENCE;
        download::download_small(host, &path, max, &mut progress)
    }

    fn large(&self, path: &str, size: u64, out: &mut File, go_on: GoOn<'_>) -> Result<(), String> {
        let (host, path) = place(path)?;
        let redirect = download::Redirect::Https;
        download::download(host, &path, size..=size, redirect, out, &mut |_| go_on())
    }

    fn create(&self, path: &Path) -> io::Result<File> {
        keep_own(File::options().write(true).create_new(true)).open(path)
    }

    fn hold(&self, path: &Path) -> io::Result<File> {
        files::lock_file(path)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> Result<(), String> {
        files::rename_new(from, to).map_err(|error| error.to_string())
    }
}
