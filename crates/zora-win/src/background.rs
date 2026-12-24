//! Beh aplikácií zo Store na pozadí v prihlásenom konte.

use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows_sys::Win32::Storage::Packaging::Appx::GetPackagesByPackageFamily;
use windows_sys::Win32::System::Registry::{KEY_QUERY_VALUE, REG_DWORD};
use zora_core::background::{Background, VALUES};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::error::{error, wide};
use crate::registry::{Key, decode, delete_key};

const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications";

/// Či prihlásené konto má aplikáciu s týmto rodinným menom.
fn is_here(package: &str) -> Result<bool, SystemError> {
    let package = wide(package)?;
    let (mut count, mut length) = (0, 0);
    // SAFETY: `package` je ukončené nulou, `count` a `length` sú miesta na výsledok. Mená balíkov
    // netreba, preto sú ich miesta nulové a dĺžky nula.
    let code = unsafe {
        GetPackagesByPackageFamily(
            package.as_ptr(),
            &mut count,
            ptr::null_mut(),
            &mut length,
            ptr::null_mut(),
        )
    };
    match code {
        ERROR_SUCCESS | ERROR_INSUFFICIENT_BUFFER => Ok(count > 0),
        code => Err(error(code)),
    }
}

pub(crate) fn read(package: &str) -> Result<Reading, SystemError> {
    if !is_here(package)? {
        return Ok(Reading::Absent("aplikácia v tomto konte nie je".to_owned()));
    }
    let key = Key::open(
        Hive::CurrentUser,
        &format!(r"{APPS}\{package}"),
        KEY_QUERY_VALUE,
    )?;
    let Some(key) = key else {
        return Ok(Reading::Found(State::BackgroundApp(Background(None))));
    };
    let mut values = [None; 5];
    for (name, value) in VALUES.into_iter().zip(&mut values) {
        *value = match key.get(name, 8)? {
            None => None,
            Some((kind, bytes)) => match decode(kind, &bytes) {
                Some(RegistryData::Dword(number)) => Some(number),
                _ => return Err(SystemError::UnexpectedType),
            },
        };
    }
    Ok(Reading::Found(State::BackgroundApp(Background(Some(
        values,
    )))))
}

/// Zapíše všetkých päť hodnôt ako okno Nastavenia; kľúč, ktorý pred zmenou nebol, zmaže.
pub(crate) fn write(package: &str, state: &Background) -> Result<(), SystemError> {
    let key = format!(r"{APPS}\{package}");
    let Some(values) = state.0 else {
        return delete_key(Hive::CurrentUser, &key);
    };
    let (key, _) = Key::create(Hive::CurrentUser, &key)?;
    for (name, value) in VALUES.into_iter().zip(values) {
        match value {
            Some(number) => key.set(name, REG_DWORD, &number.to_le_bytes())?,
            None => key.delete(name)?,
        }
    }
    Ok(())
}
