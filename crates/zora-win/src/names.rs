//! Miestny čas a meno počítača.

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::ComputerNameNetBIOS;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use zora_core::system::SystemError;

use crate::error::check_bool;
use crate::network;

/// Rok 1970 počítaný od roku 1601, v stovkách nanosekúnd.
pub(crate) const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Miestny čas: rok, mesiac, deň, hodina, minúta a sekunda. `time` sú milisekundy od roku 1970.
pub fn local_time(time: u64) -> Result<[u16; 6], SystemError> {
    let ticks = time
        .checked_mul(10_000)
        .and_then(|t| t.checked_add(UNIX_EPOCH_TICKS));
    let ticks = ticks.ok_or(SystemError::UnexpectedType)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut universal = SYSTEMTIME::default();
    // SAFETY: `file` volanie prežije a `universal` je miesto na výsledok.
    check_bool(unsafe { FileTimeToSystemTime(&file, &mut universal) })?;
    let mut local = SYSTEMTIME::default();
    // SAFETY: nulový prvý ukazovateľ znamená dnešné časové pásmo počítača; ostatné ako vyššie.
    check_bool(unsafe {
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &universal, &mut local)
    })?;
    Ok([
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
        local.wSecond,
    ])
}

/// Meno, pod ktorým počítač práve beží, najviac 15 znakov.
pub fn computer_name() -> Result<String, SystemError> {
    network::computer_name(ComputerNameNetBIOS)
}
