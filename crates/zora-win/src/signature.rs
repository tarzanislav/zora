//! Overenie podpisu ECDSA P-256 cez Windows (CNG).

use std::io::Read;
use std::ptr;

use windows_sys::Win32::Foundation::{
    NTSTATUS, STATUS_INVALID_PARAMETER, STATUS_INVALID_SIGNATURE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_KEY_HANDLE, BCryptDestroyKey, BCryptImportKeyPair, BCryptVerifySignature,
};
use zora_core::signed::{Crypto, Digest, PublicKey, Signature};
use zora_core::system::SystemError;

use crate::hash::digest;

/// Výpočty cez Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cng;

impl Crypto for Cng {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let (size, digest) = digest(data)
            .map_err(|error| SystemError::Other(format!("odtlačok sa nedá spočítať: {error}")))?;
        Ok((size, Digest(digest)))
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
