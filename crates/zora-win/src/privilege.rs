//! Práva konta, ktoré Windows pred použitím žiada výslovne zapnúť.

use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_NOT_ALL_ASSIGNED, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::core::PCWSTR;
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code};
use crate::process::open_token;

/// Právo, ktoré konto má, ale treba ho zapnúť. Platí, iba kým táto hodnota žije; potom sa vráti pôvodný
/// stav.
pub(crate) struct Privilege {
    token: OwnedHandle,
    previous: TOKEN_PRIVILEGES,
}

impl Privilege {
    /// `name` je jedna z konštánt `SE_…_NAME`.
    pub(crate) fn enable(name: PCWSTR) -> Result<Self, SystemError> {
        Self::set(name, SE_PRIVILEGE_ENABLED)
    }

    /// Zapne právo, s nulou namiesto vlastností ho vypne.
    pub(crate) fn set(name: PCWSTR, attributes: u32) -> Result<Self, SystemError> {
        let token = open_token(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?;
        let mut luid = LUID::default();
        // SAFETY: názov práva je konštanta ukončená nulou, prázdny počítač je tento a `luid` je
        // miesto na výsledok.
        check_bool(unsafe { LookupPrivilegeValueW(ptr::null(), name, &mut luid) })?;

        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: attributes,
            }],
        };
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut needed = 0;
        // SAFETY: token je otvorený s právom na zmenu, `wanted` má jednu položku podľa
        // `PrivilegeCount` a `previous` pojme práve jednu, čo hovorí aj uvedená dĺžka.
        let result = unsafe {
            AdjustTokenPrivileges(
                token.as_raw_handle(),
                0,
                &wanted,
                size_of::<TOKEN_PRIVILEGES>() as u32,
                &mut previous,
                &mut needed,
            )
        };
        // Funkcia ohlási úspech, aj keď konto právo nemá; prezradí to až kód.
        let code = last_code();
        if result == 0 || code == ERROR_NOT_ALL_ASSIGNED {
            return Err(error(code));
        }
        Ok(Self { token, previous })
    }
}

impl Drop for Privilege {
    fn drop(&mut self) {
        // Ak bolo právo zapnuté už predtým, `previous` je prázdny a nič sa nezmení.
        // SAFETY: token je ešte otvorený, `previous` vyplnil Windows a ostatné ukazovatele smú
        // byť nulové, lebo pôvodný stav sa už nepýta.
        unsafe {
            AdjustTokenPrivileges(
                self.token.as_raw_handle(),
                0,
                &self.previous,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
    }
}
