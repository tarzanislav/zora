//! Otváranie súborov a priečinkov tak, aby ich medzitým nikto nevymenil.
//!
//! Zdieľanie sa vo Windows stráži iba pri otvorení na čítanie, zápis alebo mazanie obsahu, preto
//! sa všetko otvára na čítanie, aj keď stačia údaje o súbore.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// Otvorí súbor na čítanie. Kým je otvorený, nedá sa prepísať, premenovať ani zmazať.
///
/// Odkaz sa otvorí sám, nie jeho cieľ, aby sa dal rozoznať cez [`is_link`].
pub fn open_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// Otvorí priečinok. Kým je otvorený, nedá sa premenovať ani zmazať, obsah sa však meniť smie.
/// S odkazom zaobchádza rovnako ako [`open_file`].
pub fn open_folder(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// Či otvorený súbor alebo priečinok iba odkazuje inam (junction, symbolický odkaz a podobne).
pub fn is_link(file: &File) -> io::Result<bool> {
    Ok(file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}
