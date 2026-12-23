//! Odtlačok SHA-256 a overenie podpisu ECDSA P-256. Oboje počíta Windows (CNG).

use std::io::Read;
use std::ptr;

use windows_sys::Win32::Foundation::{
    NTSTATUS, STATUS_INVALID_PARAMETER, STATUS_INVALID_SIGNATURE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash,
    BCryptDestroyHash, BCryptDestroyKey, BCryptFinishHash, BCryptHashData, BCryptImportKeyPair,
    BCryptVerifySignature,
};
use zora_core::signed::{Crypto, Digest, PublicKey, Signature};
use zora_core::system::SystemError;

/// Najväčšia časť súboru, ktorá je naraz v pamäti.
const PART: usize = 64 * 1024;

/// Výpočty cez Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cng;

impl Crypto for Cng {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let hash = Hash::new()?;
        let mut part = vec![0; PART];
        let mut size = 0;
        loop {
            let read = data
                .read(&mut part)
                .map_err(|error| SystemError::Other(format!("súbor sa nedá prečítať: {error}")))?;
            let Some(read) = part.get(..read).filter(|read| !read.is_empty()) else {
                return Ok((size, hash.finish()?));
            };
            hash.add(read)?;
            size += read.len() as u64;
        }
    }

    fn verify(
        &self,
        key: &PublicKey,
        message: &Digest,
        signature: &Signature,
    ) -> Result<bool, SystemError> {
        let key = Key::import(key)?;
        // SAFETY: kľúč je otvorený a oba ukazovatele majú presne uvedenú dĺžku; ECDSA výplň nemá,
        // preto je ukazovateľ na ňu nulový.
        let status = unsafe {
            BCryptVerifySignature(
                key.0,
                ptr::null(),
                message.0.as_ptr(),
                message.0.len() as u32,
                signature.0.as_ptr(),
                signature.0.len() as u32,
                0,
            )
        };
        match status {
            // čísla mimo rozsahu krivky ohlási ako nesprávny parameter
            STATUS_INVALID_SIGNATURE | STATUS_INVALID_PARAMETER => Ok(false),
            _ => check(status).map(|()| true),
        }
    }
}

fn check(status: NTSTATUS) -> Result<(), SystemError> {
    if status == 0 {
        Ok(())
    } else {
        Err(SystemError::Other(format!(
            "Windows nevedel overiť podpis (kód {status:#010x})"
        )))
    }
}

/// Rozpracovaný odtlačok.
struct Hash(BCRYPT_HASH_HANDLE);

impl Hash {
    fn new() -> Result<Self, SystemError> {
        let mut handle = ptr::null_mut();
        // SAFETY: `handle` je miesto na výsledok; bez vlastnej pamäte ju Windows pridelí sám a kľúč
        // obyčajný odtlačok nemá.
        check(unsafe {
            BCryptCreateHash(
                BCRYPT_SHA256_ALG_HANDLE,
                &mut handle,
                ptr::null_mut(),
                0,
                ptr::null(),
                0,
                0,
            )
        })?;
        Ok(Self(handle))
    }

    /// Prijme najviac [`PART`] bajtov.
    fn add(&self, data: &[u8]) -> Result<(), SystemError> {
        // SAFETY: odtlačok je otvorený a `data` má uvedenú dĺžku, nanajvýš `PART`.
        check(unsafe { BCryptHashData(self.0, data.as_ptr(), data.len() as u32, 0) })
    }

    fn finish(self) -> Result<Digest, SystemError> {
        let mut digest = [0; 32];
        // SAFETY: odtlačok je otvorený, dokončí sa iba raz a `digest` má presne jeho dĺžku.
        check(unsafe { BCryptFinishHash(self.0, digest.as_mut_ptr(), digest.len() as u32, 0) })?;
        Ok(Digest(digest))
    }
}

impl Drop for Hash {
    fn drop(&mut self) {
        // SAFETY: odtlačok vytvoril `new`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

/// Verejný kľúč prijatý systémom. Bod mimo krivky Windows odmietne.
struct Key(BCRYPT_KEY_HANDLE);

impl Key {
    fn import(key: &PublicKey) -> Result<Self, SystemError> {
        // Hlavička BCRYPT_ECCKEY_BLOB: druh kľúča a dĺžka jednej súradnice, za ňou X a Y.
        let mut blob = Vec::with_capacity(8 + key.0.len());
        blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
        blob.extend(32_u32.to_le_bytes());
        blob.extend(key.0);
        let mut handle = ptr::null_mut();
        // SAFETY: `blob` má uvedenú dĺžku aj tvar, `handle` je miesto na výsledok a verejný kľúč nie
        // je zašifrovaný iným.
        check(unsafe {
            BCryptImportKeyPair(
                BCRYPT_ECDSA_P256_ALG_HANDLE,
                ptr::null_mut(),
                BCRYPT_ECCPUBLIC_BLOB,
                &mut handle,
                blob.as_ptr(),
                blob.len() as u32,
                0,
            )
        })?;
        Ok(Self(handle))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: kľúč otvoril `import`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { BCryptDestroyKey(self.0) };
    }
}
