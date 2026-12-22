//! Skratka 5× Shift, ktorá zapína Lepkavé klávesy.

use windows_sys::Win32::UI::Accessibility::{
    SKF_HOTKEYACTIVE, SKF_STICKYKEYSON, STICKYKEYS, STICKYKEYS_FLAGS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETSTICKYKEYS, SPI_SETSTICKYKEYS, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SystemParametersInfoW,
};
use zora_core::state::State;
use zora_core::system::{Reading, SystemError};

use crate::error::check_bool;

const SIZE: u32 = size_of::<STICKYKEYS>() as u32;
const IN_USE: &str = "Lepkavé klávesy sú zapnuté, preto ich skratka ostáva";

fn flags() -> Result<STICKYKEYS_FLAGS, SystemError> {
    let mut keys = STICKYKEYS {
        cbSize: SIZE,
        dwFlags: 0,
    };
    // SAFETY: táto otázka vypĺňa STICKYKEYS, ktorej dĺžka je v oboch určených miestach.
    check_bool(unsafe {
        SystemParametersInfoW(SPI_GETSTICKYKEYS, SIZE, (&raw mut keys).cast(), 0)
    })?;
    Ok(keys.dwFlags)
}

pub(crate) fn read() -> Result<Reading, SystemError> {
    let flags = flags()?;
    Ok(if flags & SKF_STICKYKEYSON == 0 {
        Reading::Found(State::Switch(flags & SKF_HOTKEYACTIVE != 0))
    } else {
        Reading::Absent(IN_USE.to_owned())
    })
}

/// Mení jediný príznak, ostatné ostanú. Kto funkciu používa, tomu sa nezmení nič, ani keby si ju
/// zapol až po čítaní.
pub(crate) fn write(enabled: bool) -> Result<(), SystemError> {
    let flags = flags()?;
    if flags & SKF_STICKYKEYSON != 0 {
        return Err(SystemError::Other(IN_USE.to_owned()));
    }
    let mut keys = STICKYKEYS {
        cbSize: SIZE,
        dwFlags: if enabled {
            flags | SKF_HOTKEYACTIVE
        } else {
            flags & !SKF_HOTKEYACTIVE
        },
    };
    // SAFETY: `keys` je vyplnená štruktúra pre túto zmenu, jej dĺžka sedí a volanie prežije.
    check_bool(unsafe {
        SystemParametersInfoW(
            SPI_SETSTICKYKEYS,
            SIZE,
            (&raw mut keys).cast(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    })
}
