//! Otváranie súboru programu a jeho priečinka.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// Otvorí súbor na čítanie. Kým je otvorený, nedá sa prepísať, premenovať ani zmazať.
pub fn lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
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
