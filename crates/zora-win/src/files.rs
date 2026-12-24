//! Otváranie súboru programu a jeho priečinka, voľné miesto na disku.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDiskFreeSpaceExW, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use zora_core::system::SystemError;

use crate::error::check_bool;
use crate::security::wide_path;

/// Voľné miesto na disku, na ktorom je tento priečinok.
pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = wide_path(folder.as_os_str()).ok()?;
    space(&folder).map(|(_, free)| free)
}

/// Veľkosť a voľné miesto disku s týmto priečinkom; `folder` je text ukončený nulou.
pub(crate) fn space(folder: &[u16]) -> Option<(u64, u64)> {
    if folder.last() != Some(&0) {
        return None;
    }
    let (mut size, mut free) = (0, 0);
    // SAFETY: `folder` je ukončený nulou, `size` a `free` sú miesta na výsledok; miesto pre toto
    // konto netreba, ten ukazovateľ smie byť nulový.
    let done =
        unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), ptr::null_mut(), &mut size, &mut free) };
    (done != 0).then_some((size, free))
}

/// Otvorí súbor na čítanie. Kým je otvorený, nedá sa prepísať, premenovať ani zmazať.
pub fn lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

/// Premenuje súbor. Keď cieľ už je, neurobí nič; `std::fs::rename` by ho prepísal.
pub fn rename_new(from: &Path, to: &Path) -> Result<(), SystemError> {
    let (from, to) = (wide_path(from.as_os_str())?, wide_path(to.as_os_str())?);
    // SAFETY: obe cesty sú ukončené nulou a volanie prežijú.
    check_bool(unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) })
}

/// Otvorí disk s týmto písmenom iba na otázky o ňom. Obsah sa takto čítať nedá, preto netreba práva
/// správcu.
pub(crate) fn open_volume(letter: char) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(format!(r"\\.\{letter}:"))
}

/// Otvorí priečinok, aby sa dali prečítať jeho práva.
pub fn open_folder(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// Otvorí samotný priečinok, nie cieľ odkazu. Kým je otvorený, nedá sa premenovať, zmazať ani
/// nahradiť odkazom inam; súbory v ňom vznikať môžu.
pub fn hold_folder(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// Otvorí samotný súbor, nie cieľ odkazu. Kým je otvorený, nedá sa prepísať ani nahradiť odkazom.
pub fn hold_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}
