//! Zabezpečenie súborov a objektov Windows v textovom tvare (SDDL), priečinok konta a náhodné
//! čísla. Čo je bezpečné, posudzuje `zora-helper`; tu sú iba volania.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::Foundation::{LocalFree, S_OK};
use windows_sys::Win32::Globalization::lstrlenW;
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, MakeAbsoluteSD, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows_sys::core::{GUID, PWSTR};
use zora_core::system::SystemError;

use crate::error::{check, check_bool, wide};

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

/// To isté zabezpečenie, zložené z ukazovateľov na jednotlivé časti. COM iný tvar neprijme. Časti sú
/// v ňom samom, preto sa z miesta nehýbe.
pub(crate) struct Absolute(Box<[[u64; 64]; 4]>);

impl Absolute {
    pub(crate) fn new(descriptor: &Descriptor) -> Result<Self, SystemError> {
        let mut parts = Box::new([[0; 64]; 4]);
        let [whole, access, owner, group] = &mut *parts;
        let size = || size_of::<[u64; 64]>() as u32;
        let (mut sizes, mut none) = ([size(), size(), size(), size()], 0);
        let [whole_size, access_size, owner_size, group_size] = &mut sizes;
        // SAFETY: `descriptor` je platný, každé miesto na výsledok je zarovnané a má uvedenú dĺžku. Zoznam
        // na sledovanie prístupov v ňom nie je, preto má nulové miesto aj dĺžku.
        check_bool(unsafe {
            MakeAbsoluteSD(
                descriptor.as_ptr(),
                whole.as_mut_ptr().cast(),
                whole_size,
                access.as_mut_ptr().cast(),
                access_size,
                ptr::null_mut(),
                &mut none,
                owner.as_mut_ptr().cast(),
                owner_size,
                group.as_mut_ptr().cast(),
                group_size,
            )
        })?;
        Ok(Self(parts))
    }

    pub(crate) fn as_ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0.as_ptr().cast_mut().cast()
    }
}

/// Vlastník a prístupy otvoreného priečinka v tvare SDDL.
pub fn describe(file: &File) -> Result<String, SystemError> {
    let parts = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `file` je otvorený, `descriptor` je miesto na výsledok a nulové ukazovatele
    // znamenajú, že jednotlivé časti osobitne nechceme.
    check(unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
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

/// Priečinok s údajmi programov prihláseného konta na tomto počítači.
pub fn local_app_data() -> Result<PathBuf, SystemError> {
    known_folder(&FOLDERID_LocalAppData)
}

/// Priečinok Stiahnuté prihláseného konta.
pub fn downloads() -> Result<PathBuf, SystemError> {
    known_folder(&FOLDERID_Downloads)
}

/// Priečinok, ktorý pozná Windows, pre konto, pod ktorým program beží.
pub(crate) fn known_folder(id: &GUID) -> Result<PathBuf, SystemError> {
    let mut path: PWSTR = ptr::null_mut();
    let flags = KF_FLAG_DEFAULT.cast_unsigned();
    // SAFETY: `id` a `path` volanie prežijú; nulový token znamená konto, pod ktorým program beží.
    let result = unsafe { SHGetKnownFolderPath(id, flags, ptr::null_mut(), &mut path) };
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

/// Naplní pamäť náhodnými bajtmi zo systémového generátora.
pub fn random(bytes: &mut [u8]) -> Result<(), SystemError> {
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
    Ok(())
}

/// Náhodných 256 bitov zo systémového generátora ako 64 šestnástkových číslic.
pub fn random_key() -> Result<String, SystemError> {
    let mut bytes = [0_u8; 32];
    random(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
