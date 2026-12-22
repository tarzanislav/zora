//! Ukázanie súboru v Prieskumníkovi.

use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::S_OK;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
use zora_core::system::SystemError;

use crate::process::Com;
use crate::security::wide_path;

/// Označenie súboru pre Prieskumníka; uvoľní sa samo.
struct Item(*mut ITEMIDLIST);

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: označenie pridelil Windows, patrí iba tejto hodnote a uvoľňuje sa raz.
        unsafe { ILFree(self.0) };
    }
}

/// Otvorí v Prieskumníkovi priečinok, v ktorom súbor je, a súbor v ňom vyberie. Samotný súbor sa
/// neotvorí ani nespustí, nech je to čokoľvek.
pub fn show_file(path: &Path) -> Result<(), SystemError> {
    let failed = || SystemError::Other("Prieskumník priečinok neotvoril".to_owned());
    let _com = Com::start();
    let path = wide_path(path.as_os_str())?;
    // SAFETY: `path` je ukončená nulou a volanie prežije.
    let item = Item(unsafe { ILCreateFromPathW(path.as_ptr()) });
    if item.0.is_null() {
        return Err(failed());
    }
    // SAFETY: `item` je platné označenie a volanie prežije. Keď je počet nula, vyberie sa samotný
    // `item` vo svojom priečinku a zoznam má byť nulový.
    let result = unsafe { SHOpenFolderAndSelectItems(item.0, 0, ptr::null(), 0) };
    if result == S_OK {
        Ok(())
    } else {
        Err(failed())
    }
}
