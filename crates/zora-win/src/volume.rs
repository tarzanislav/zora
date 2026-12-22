//! Názov disku, na ktorom je Windows.

use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, SetVolumeLabelW};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code, wide};

/// Koreň disku s Windows, napríklad `C:\`, ukončený nulou. Určuje ho Windows, nie premenné
/// prostredia ani okno.
pub(crate) fn root() -> Result<[u16; 4], SystemError> {
    let mut path = [0; 261];
    // SAFETY: `path` je miesto na výsledok a číslo je jeho skutočná dĺžka.
    if unsafe { GetSystemWindowsDirectoryW(path.as_mut_ptr(), path.len() as u32) } == 0 {
        return Err(error(last_code()));
    }
    let [drive, colon, slash, ..] = path;
    if [colon, slash] == [u16::from(b':'), u16::from(b'\\')] {
        Ok([drive, colon, slash, 0])
    } else {
        Err(SystemError::UnexpectedType)
    }
}

pub(crate) fn read() -> Result<String, SystemError> {
    let root = root()?;
    let mut label = [0; 261];
    // SAFETY: `root` je ukončený nulou, `label` je miesto na výsledok a číslo jeho skutočná dĺžka;
    // ostatné údaje netreba, tie ukazovatele smú byť nulové.
    check_bool(unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        )
    })?;
    let label = label.split(|unit| *unit == 0).next().unwrap_or_default();
    // Názov, ktorý nie je platný text, by sa nedal vrátiť presne.
    String::from_utf16(label).map_err(|_| SystemError::UnexpectedType)
}

/// Prázdny text názov zmaže.
pub(crate) fn write(label: &str) -> Result<(), SystemError> {
    let (root, label) = (root()?, wide(label)?);
    // SAFETY: oba texty sú ukončené nulou a volanie prežijú.
    check_bool(unsafe { SetVolumeLabelW(root.as_ptr(), label.as_ptr()) })
}
