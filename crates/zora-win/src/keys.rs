//! Ochrana tajných kľúčov pre nástroj vlastníka: zašifrovanie pre konto, šifra zálohy a súbor, ktorý
//! otvorí iba vlastník.
//!
//! Zapína ho voľba `kluce` v `Cargo.toml`, `Zora.exe` ju nemá. Čo s kľúčmi robiť, rozhoduje
//! `zora-signer`; tu sú iba volania. Chyby nikdy neobsahujú údaje, s ktorými sa pracovalo.

use std::ffi::c_void;
use std::fs::File;
use std::hint::black_box;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, NTSTATUS};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_AES_GCM_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO,
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION, BCRYPT_HMAC_SHA256_ALG_HANDLE,
    BCRYPT_KEY_HANDLE, BCryptDecrypt, BCryptDeriveKeyPBKDF2, BCryptDestroyKey, BCryptEncrypt,
    BCryptGenerateSymmetricKey, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    CryptUnprotectData,
};
use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code};
use crate::process::account_sid;
use crate::security::{Descriptor, Local, wide_path};

pub use crate::security::random;

/// Dĺžka značky, ktorá prezradí zmenu zašifrovaných údajov.
pub const TAG: usize = 16;

/// Oddeľuje naše údaje od údajov iných programov toho istého konta.
const PURPOSE: &[u8] = b"ZORA podpisovy kluc v1";

fn done(status: NTSTATUS) -> Result<(), SystemError> {
    if status < 0 {
        return Err(SystemError::Other(format!(
            "šifrovanie vo Windows hlási chybu {status:#010x}"
        )));
    }
    Ok(())
}

/// Opis údajov pre DPAPI. Platí, kým žijú `data`.
fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        // Windows vstup iba číta, typ v jeho opise je spoločný s výstupom.
        pbData: data.as_ptr().cast_mut(),
    }
}

/// Skopíruje výsledok DPAPI a pôvodné miesto prepíše nulami.
///
/// # Safety
/// `out` musí vyplniť Windows a nesmie ho použiť nič iné.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let memory = Local(out.pbData);
    // SAFETY: podľa volajúceho tam Windows zapísal presne toľkoto bajtov a nikto iný ich nečíta.
    let bytes = unsafe { std::slice::from_raw_parts_mut(memory.0, out.cbData as usize) };
    let copy = bytes.to_vec();
    bytes.fill(0);
    black_box(bytes);
    copy
}

/// Zašifruje údaje tak, že ich otvorí iba toto konto na tomto počítači (DPAPI).
pub fn protect(data: &[u8]) -> Result<Vec<u8>, SystemError> {
    let (input, purpose) = (blob(data), blob(PURPOSE));
    let mut out = blob(&[]);
    // SAFETY: oba vstupy majú presnú dĺžku a volanie prežijú, `out` je miesto na výsledok; opis,
    // rezervovaný údaj ani okienko netreba, tie ukazovatele smú byť nulové.
    check_bool(unsafe {
        CryptProtectData(
            &input,
            ptr::null(),
            &purpose,
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    })?;
    // SAFETY: `out` práve vyplnil Windows a je iba náš.
    Ok(unsafe { take(out) })
}

/// Otvorí, čo zašifroval [`protect`]. Výsledok má volajúci po použití prepísať.
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, SystemError> {
    let (input, purpose) = (blob(data), blob(PURPOSE));
    let mut out = blob(&[]);
    // SAFETY: platí to isté čo pri zašifrovaní.
    check_bool(unsafe {
        CryptUnprotectData(
            &input,
            ptr::null_mut(),
            &purpose,
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    })?;
    // SAFETY: `out` práve vyplnil Windows a je iba náš.
    Ok(unsafe { take(out) })
}

/// Kľúč z hesla (PBKDF2-HMAC-SHA-256). Má ho po použití prepísať volajúci.
pub fn derive(password: &[u8], salt: &[u8], rounds: u32) -> Result<[u8; 32], SystemError> {
    let mut key = [0; 32];
    // SAFETY: prvý údaj je stála značka algoritmu, ostatné ukazovatele majú presne uvedenú dĺžku.
    done(unsafe {
        BCryptDeriveKeyPBKDF2(
            BCRYPT_HMAC_SHA256_ALG_HANDLE,
            password.as_ptr(),
            password.len() as u32,
            salt.as_ptr(),
            salt.len() as u32,
            u64::from(rounds),
            key.as_mut_ptr(),
            key.len() as u32,
            0,
        )
    })?;
    Ok(key)
}

/// Kľúč šifry AES-256 v režime GCM; zruší sa sám.
struct Cipher(BCRYPT_KEY_HANDLE);

impl Cipher {
    fn new(key: &[u8; 32]) -> Result<Self, SystemError> {
        let mut handle: BCRYPT_KEY_HANDLE = ptr::null_mut();
        // SAFETY: prvý údaj je stála značka algoritmu, `handle` je miesto na výsledok a `key` má uvedenú
        // dĺžku; nulové miesto na objekt znamená, že pamäť pridelí Windows.
        done(unsafe {
            BCryptGenerateSymmetricKey(
                BCRYPT_AES_GCM_ALG_HANDLE,
                &mut handle,
                ptr::null_mut(),
                0,
                key.as_ptr(),
                key.len() as u32,
                0,
            )
        })?;
        Ok(Self(handle))
    }
}

impl Drop for Cipher {
    fn drop(&mut self) {
        // SAFETY: kľúč vytvoril `new`, patrí iba tejto hodnote a ruší sa raz.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

/// Jednorazové číslo, nešifrovaná hlavička a značka. Platí, kým žijú všetky tri.
fn details(
    nonce: &[u8; 12],
    head: &[u8],
    tag: &mut [u8; TAG],
) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        // Windows číslo aj hlavičku iba číta.
        pbNonce: nonce.as_ptr().cast_mut(),
        cbNonce: nonce.len() as u32,
        pbAuthData: head.as_ptr().cast_mut(),
        cbAuthData: head.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: TAG as u32,
        ..Default::default()
    }
}

/// Zašifruje údaje (AES-256-GCM). Za nimi je značka, ktorá chráni aj hlavičku. To isté `nonce` sa s tým
/// istým kľúčom nesmie použiť dvakrát.
pub fn seal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    head: &[u8],
    data: &[u8],
) -> Result<Vec<u8>, SystemError> {
    let cipher = Cipher::new(key)?;
    let mut tag = [0; TAG];
    let details = details(nonce, head, &mut tag);
    let mut sealed = vec![0; data.len()];
    let mut size = 0;
    // SAFETY: kľúč je otvorený, `details` a všetky miesta v ňom volanie prežijú, `data` aj `sealed` majú
    // rovnakú, presne uvedenú dĺžku. Začiatočný blok pri jedinom volaní netreba.
    done(unsafe {
        BCryptEncrypt(
            cipher.0,
            data.as_ptr(),
            data.len() as u32,
            (&raw const details).cast::<c_void>(),
            ptr::null_mut(),
            0,
            sealed.as_mut_ptr(),
            sealed.len() as u32,
            &mut size,
            0,
        )
    })?;
    sealed.extend(tag);
    Ok(sealed)
}

/// Otvorí, čo zašifroval [`seal`]. Pri zlom kľúči a každej zmene je to chyba. Výsledok má volajúci po
/// použití prepísať.
pub fn unseal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    head: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, SystemError> {
    let short = || SystemError::Other("zašifrované údaje sú krátke".to_owned());
    let (sealed, tag) = sealed.split_last_chunk::<TAG>().ok_or_else(short)?;
    let cipher = Cipher::new(key)?;
    let mut tag = *tag;
    let details = details(nonce, head, &mut tag);
    let mut data = vec![0; sealed.len()];
    let mut size = 0;
    // SAFETY: platí to isté čo pri zašifrovaní; značku teraz Windows iba číta.
    done(unsafe {
        BCryptDecrypt(
            cipher.0,
            sealed.as_ptr(),
            sealed.len() as u32,
            (&raw const details).cast::<c_void>(),
            ptr::null_mut(),
            0,
            data.as_mut_ptr(),
            data.len() as u32,
            &mut size,
            0,
        )
    })?;
    Ok(data)
}

/// Založí súbor, ktorý číta a mení iba toto konto, ani správca počítača nie bez toho, aby si práva najprv
/// prisvojil. Existujúci súbor nikdy neotvorí.
pub fn create_private(path: &Path) -> Result<File, SystemError> {
    let account = account_sid()?;
    let descriptor = Descriptor::new(&format!("O:{account}D:P(A;;FA;;;{account})"))?;
    let attributes = descriptor.attributes();
    let path = wide_path(path.as_os_str())?;
    // SAFETY: `path` je ukončený nulou, `attributes` aj zabezpečenie v nich volanie prežijú a vzorový
    // súbor netreba.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            0,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(error(last_code()));
    }
    // SAFETY: súbor je práve otvorený a nepatrí nikomu inému.
    Ok(unsafe { File::from_raw_handle(handle) })
}
