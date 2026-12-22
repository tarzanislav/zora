//! Chyby Windows a texty pre jeho funkcie.

use std::io;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_NOT_ALL_ASSIGNED,
    ERROR_PRIVILEGE_NOT_HELD, ERROR_SUCCESS, WIN32_ERROR,
};
use windows_sys::core::BOOL;
use zora_core::system::SystemError;

/// Preloží kód chyby. Neznáme kódy opíše Windows vo svojom jazyku.
pub(crate) fn error(code: WIN32_ERROR) -> SystemError {
    match code {
        ERROR_ACCESS_DENIED
        | ERROR_ACCESS_DISABLED_BY_POLICY
        | ERROR_NOT_ALL_ASSIGNED
        | ERROR_PRIVILEGE_NOT_HELD => SystemError::Denied,
        _ => {
            let text = io::Error::from_raw_os_error(code.cast_signed());
            SystemError::Other(format!("Windows hlási chybu: {text}"))
        }
    }
}

/// Kód chyby posledného volania v tomto vlákne. Volá sa hneď po ňom, inak ho iné volanie prepíše.
pub(crate) fn last_code() -> WIN32_ERROR {
    io::Error::last_os_error()
        .raw_os_error()
        .map_or(ERROR_SUCCESS, i32::cast_unsigned)
}

/// Výsledok funkcie, ktorá vracia priamo kód chyby.
pub(crate) fn check(code: WIN32_ERROR) -> Result<(), SystemError> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(error(code))
    }
}

/// Výsledok funkcie, ktorá vracia úspech a kód chyby necháva bokom.
pub(crate) fn check_bool(result: BOOL) -> Result<(), SystemError> {
    if result == 0 {
        Err(error(last_code()))
    } else {
        Ok(())
    }
}

/// Text v UTF-16 ukončený nulou. Nulu vnútri odmietne: Windows by text skrátil a zmenilo by sa
/// iné miesto, než sa malo.
pub(crate) fn wide(text: &str) -> Result<Vec<u16>, SystemError> {
    if text.contains('\0') {
        return Err(SystemError::Other("názov obsahuje nulový znak".to_owned()));
    }
    Ok(text.encode_utf16().chain([0]).collect())
}
