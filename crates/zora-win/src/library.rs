//! Funkcie Windows z knižníc, na ktoré program nie je pevne naviazaný, lebo ich potrebuje iba zriedka.

use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::core::PCSTR;
use zora_core::system::SystemError;

use crate::error::{error, last_code, wide};

/// Funkcia bez typu; ten správny jej dá až volajúci.
pub(crate) type Function = unsafe extern "system" fn() -> isize;

/// Nájde funkciu v knižnici, ktorá smie byť iba v System32. Knižnica ostane načítaná do konca programu.
///
/// # Safety
/// `name` musí ukazovať na platný text ukončený nulou.
pub(crate) unsafe fn function(library: &str, name: PCSTR) -> Result<Function, SystemError> {
    let library = wide(library)?;
    // SAFETY: `library` je ukončený nulou, rezervovaný údaj má byť nulový.
    let module = unsafe {
        LoadLibraryExW(
            library.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return Err(error(last_code()));
    }
    // SAFETY: knižnica je načítaná a platnosť názvu zaručuje volajúci.
    unsafe { GetProcAddress(module, name) }.ok_or_else(|| error(last_code()))
}
