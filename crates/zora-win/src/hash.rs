//! Odtlačok SHA-256 cez Windows (CNG).

use std::io::{self, Read};
use std::ptr;

use windows_sys::Win32::Foundation::NTSTATUS;
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
    BCryptFinishHash, BCryptHashData,
};
use zora_core::signed::{Digest, Digests};
use zora_core::system::SystemError;

/// Odtlačky, ktoré počíta Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cng;

impl Digests for Cng {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let (size, digest) = digest(data)
            .map_err(|error| SystemError::Other(format!("odtlačok sa nedá spočítať: {error}")))?;
        Ok((size, Digest(digest)))
    }
}

/// Rozpočítaný odtlačok; uvoľní sa sám.
struct Hash(BCRYPT_HASH_HANDLE);

impl Drop for Hash {
    fn drop(&mut self) {
        // SAFETY: odtlačok založil BCryptCreateHash, patrí iba tejto hodnote a uvoľňuje sa raz.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

fn done(status: NTSTATUS) -> io::Result<()> {
    if status < 0 {
        return Err(io::Error::other("Windows nespočítal odtlačok"));
    }
    Ok(())
}

/// Odtlačok všetkého, čo sa dá prečítať, ako 64 malých šestnástkových číslic.
pub fn sha256(mut content: impl Read) -> io::Result<String> {
    let (_, digest) = digest(&mut content)?;
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Prečíta údaje do konca po častiach a vráti ich veľkosť a odtlačok.
fn digest(content: &mut dyn Read) -> io::Result<(u64, [u8; 32])> {
    let mut hash: BCRYPT_HASH_HANDLE = ptr::null_mut();
    // SAFETY: prvý údaj je stála značka algoritmu, `hash` je miesto na výsledok; nulové ukazovatele
    // znamenajú, že pamäť pridelí Windows a kľúč tento odtlačok nemá.
    done(unsafe {
        BCryptCreateHash(
            BCRYPT_SHA256_ALG_HANDLE,
            &mut hash,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            0,
        )
    })?;
    let hash = Hash(hash);
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let count = content.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let part = &buffer[..count];
        // SAFETY: odtlačok je založený a `part` má presne uvedenú dĺžku.
        done(unsafe { BCryptHashData(hash.0, part.as_ptr(), part.len() as u32, 0) })?;
        size += part.len() as u64;
    }
    let mut result = [0_u8; 32];
    // SAFETY: odtlačok je založený a `result` má presne uvedenú dĺžku.
    done(unsafe { BCryptFinishHash(hash.0, result.as_mut_ptr(), result.len() as u32, 0) })?;
    Ok((size, result))
}
