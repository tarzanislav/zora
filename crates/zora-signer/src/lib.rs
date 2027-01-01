//! Nástroj vlastníka: kľúče v súbore, ich záloha a zloženie dvoch podpisov vydania.
//!
//! Nie je súčasťou `Zora.exe` a GitHub ho k podpisovaniu nepoužíva, podpisuje sa iba na počítači
//! vlastníka. Volajú ho skripty v `nastroje/`, postup je v `docs/vydanie.md`.
//!
//! Tajné hodnoty nástroj nikdy nevypíše, nie sú ani v chybách a na príkazovom riadku ich neprijme. Po
//! použití ich prepíše; kópie v registroch a na zásobníku prepísať nevie. Existujúci súbor nikdy
//! neprepíše. Windows zastupuje [`System`], takže sa rozhodovanie dá skúšať na každom systéme.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod backup;
pub mod keys;
pub mod sign;
#[cfg(windows)]
pub mod windows;

use std::path::Path;

use zora_core::secret::Secret;
use zora_sign::zotri;

/// Tajné bajty. Vypísať ani skopírovať sa nedajú a pri zahodení sa prepíšu.
pub struct Hidden(Vec<u8>);

impl Hidden {
    /// Prevezme bajty. Nesmú mať ďalšiu kópiu.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Samotné bajty, iba na výpočet.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        zotri(&mut self.0);
    }
}

/// Čo treba od Windows. Chyba je veta pre človeka bez údajov, s ktorými sa pracovalo.
pub trait System {
    /// Naplní pamäť náhodou zo systému.
    fn random(&self, bytes: &mut [u8]) -> Result<(), String>;

    /// Zašifruje údaje tak, že ich otvorí iba toto konto na tomto počítači.
    fn protect(&self, data: &Hidden) -> Result<Vec<u8>, String>;

    /// Otvorí, čo zašifroval [`System::protect`].
    fn unprotect(&self, data: &[u8]) -> Result<Hidden, String>;

    /// Kľúč z hesla, PBKDF2-HMAC-SHA-256, 32 bajtov.
    fn derive(&self, password: &Hidden, salt: &[u8], rounds: u32) -> Result<Hidden, String>;

    /// Zašifruje údaje cez AES-256-GCM a pridá značku, ktorá chráni aj `head`.
    fn seal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        data: &Hidden,
    ) -> Result<Vec<u8>, String>;

    /// Otvorí, čo zašifroval [`System::seal`]. Zlý kľúč alebo zmena je chyba.
    fn unseal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        sealed: &[u8],
    ) -> Result<Hidden, String>;

    /// Založí súbor, ktorý otvorí iba toto konto, a zapíše doň. Keď už je, neurobí nič a vráti chybu.
    fn create_private(&self, path: &Path, content: &[u8]) -> Result<(), String>;

    /// Či majú oba priečinky to isté písmeno disku. Že je druhý naozaj USB kľúč, to neprezradí.
    fn same_disk(&self, one: &Path, other: &Path) -> Result<bool, String>;

    /// Opýta sa človeka na heslo. Pri písaní ho nesmie byť vidno.
    fn password(&self, question: &str) -> Result<Secret, String>;
}

/// Priečinok s repozitárom sa odosiela na GitHub, tajný kľúč ani jeho záloha doň nepatria.
fn outside_repository(folder: &Path) -> Result<(), String> {
    let failed = |error| format!("{}: {error}", folder.display());
    let real = folder.canonicalize().map_err(failed)?;
    if real.ancestors().any(|part| part.join(".git").exists()) {
        return Err(format!(
            "{} je v priečinku s repozitárom, kľúče doň nepatria. Vyber iný",
            folder.display()
        ));
    }
    Ok(())
}
