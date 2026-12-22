//! Zabezpečenie súborov a objektov Windows v textovom tvare (SDDL), známe priečinky a náhodné
//! čísla. Čo je bezpečné, posudzuje `zora-helper`; tu sú iba volania.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, HANDLE, LocalFree, S_OK};
use windows_sys::Win32::Globalization::lstrlenW;
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT, SE_OBJECT_TYPE,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_ProgramData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows_sys::core::PWSTR;
use zora_core::system::SystemError;

use crate::error::{check, check_bool, error, last_code, wide};

/// Pamäť, ktorú pridelil Windows a uvoľňuje sa cez `LocalFree`; uvoľní sa sama.
pub(crate) struct Local<T>(pub(crate) *mut T);

impl<T> Drop for Local<T> {
    fn drop(&mut self) {
        // SAFETY: hodnotu pridelil Windows práve na uvoľnenie cez LocalFree, patrí iba tejto
        // hodnote a uvoľňuje sa raz; nulový ukazovateľ je povolený.
        unsafe { LocalFree(self.0.cast()) };
    }
}

/// Skopíruje text, ktorý pripravil Windows.
///
/// # Safety
/// `text` musí ukazovať na platný text ukončený nulou.
pub(crate) unsafe fn copy_text(text: *const u16) -> OsString {
    // SAFETY: platnosť textu zaručuje volajúci.
    let length = unsafe { lstrlenW(text) };
    // SAFETY: Windows práve napočítal toľko znakov pred ukončovacou nulou.
    let units = unsafe { std::slice::from_raw_parts(text, usize::try_from(length).unwrap_or(0)) };
    OsString::from_wide(units)
}

/// Cesta pre funkcie Windows. Nulu vnútri odmietne rovnako ako [`wide`].
pub(crate) fn wide_path(path: &OsStr) -> Result<Vec<u16>, SystemError> {
    let units: Vec<u16> = path.encode_wide().collect();
    if units.contains(&0) {
        return Err(SystemError::Other("cesta obsahuje nulový znak".to_owned()));
    }
    Ok(units.into_iter().chain([0]).collect())
}

/// Zabezpečenie nového objektu.
pub(crate) struct Descriptor(Local<c_void>);

impl Descriptor {
    pub(crate) fn new(sddl: &str) -> Result<Self, SystemError> {
        let text = wide(sddl)?;
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: `text` je ukončený nulou, `descriptor` je miesto na výsledok a na dĺžku sa
        // nepýtame, vtedy smie byť ukazovateľ nulový.
        check_bool(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        })?;
        Ok(Self(Local(descriptor)))
    }

    pub(crate) fn as_ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0.0
    }

    /// Nový objekt s týmto zabezpečením; iný program ho nezdedí. Platí, kým žije `self`.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.as_ptr(),
            bInheritHandle: 0,
        }
    }
}

/// Vlastník a prístupy otvoreného súboru alebo priečinka v tvare SDDL.
pub fn describe(file: &File) -> Result<String, SystemError> {
    describe_object(file.as_raw_handle(), SE_FILE_OBJECT)
}

pub(crate) fn describe_object(object: HANDLE, kind: SE_OBJECT_TYPE) -> Result<String, SystemError> {
    let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: neplatný `object` ohlási chybu, `descriptor` je miesto na výsledok a nulové ukazovatele
    // znamenajú, že jednotlivé časti osobitne nechceme.
    check(unsafe {
        GetSecurityInfo(
            object,
            kind,
            parts,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    })?;
    let descriptor = Local(descriptor);
    let mut text: PWSTR = ptr::null_mut();
    // SAFETY: `descriptor` práve vyplnil Windows a `text` je miesto na výsledok.
    check_bool(unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            parts,
            &mut text,
            ptr::null_mut(),
        )
    })?;
    let text = Local(text);
    // SAFETY: po úspechu je `text` platný text ukončený nulou.
    Ok(unsafe { copy_text(text.0) }.to_string_lossy().into_owned())
}

/// Vytvorí priečinok rovno s daným zabezpečením. Existujúci nechá tak; či mu možno veriť, musí
/// volajúci overiť vždy, aj po vytvorení.
pub fn create_folder(path: &Path, sddl: &str) -> Result<(), SystemError> {
    let descriptor = Descriptor::new(sddl)?;
    let attributes = descriptor.attributes();
    let path = wide_path(path.as_os_str())?;
    // SAFETY: `path` je ukončená nulou, `attributes` aj `descriptor` volanie prežijú.
    let created = unsafe { CreateDirectoryW(path.as_ptr(), &attributes) };
    match last_code() {
        code if created == 0 && code != ERROR_ALREADY_EXISTS => Err(error(code)),
        _ => Ok(()),
    }
}

/// Priečinky, ktorých umiestnenie určuje Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownFolder {
    /// Spoločné údaje programov, spravidla `C:\ProgramData`.
    ProgramData,
    /// Údaje programov prihláseného konta na tomto počítači.
    LocalAppData,
}

/// Cesta podľa Windows. Premenné prostredia sa nepoužívajú, môže ich zmeniť každý program.
pub fn known_folder(folder: KnownFolder) -> Result<PathBuf, SystemError> {
    let id = match folder {
        KnownFolder::ProgramData => FOLDERID_ProgramData,
        KnownFolder::LocalAppData => FOLDERID_LocalAppData,
    };
    let mut path: PWSTR = ptr::null_mut();
    let flags = KF_FLAG_DEFAULT.cast_unsigned();
    // SAFETY: `id` a `path` volanie prežijú; nulový token znamená konto, pod ktorým program beží.
    let result = unsafe { SHGetKnownFolderPath(&id, flags, ptr::null_mut(), &mut path) };
    let text = if result == S_OK {
        // SAFETY: po úspechu je `path` platný text ukončený nulou.
        Ok(unsafe { copy_text(path) }.into())
    } else {
        Err(SystemError::Other(format!(
            "Windows neprezradil umiestnenie priečinka ({result:#010x})"
        )))
    };
    // SAFETY: podľa Microsoftu sa cesta uvoľňuje takto aj po neúspechu; nulová je povolená.
    unsafe { CoTaskMemFree(path.cast()) };
    text
}

/// Náhodných 256 bitov zo systémového generátora ako 64 šestnástkových číslic.
pub fn random_key() -> Result<String, SystemError> {
    let mut bytes = [0_u8; 32];
    // SAFETY: `bytes` má presne uvedenú dĺžku; pri tejto voľbe má byť prvý ukazovateľ nulový.
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(SystemError::Other(
            "Windows nevytvoril náhodné číslo".to_owned(),
        ));
    }
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
