//! Reštart počítača. Žiada oň iba človek v okne, po behu, ktorý ho potrebuje.

use windows_sys::Win32::Security::SE_SHUTDOWN_NAME;
use windows_sys::Win32::System::Shutdown::{
    EWX_REBOOT, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OPERATINGSYSTEM,
    SHTDN_REASON_MINOR_RECONFIG,
};
use zora_core::system::SystemError;

use crate::error::check_bool;
use crate::privilege::Privilege;

/// Požiada Windows o bežný reštart, ako z ponuky Štart. Programy sa nezatvárajú násilím: kto má
/// neuloženú prácu, toho sa Windows opýta a reštart sa dá zrušiť.
pub fn restart() -> Result<(), SystemError> {
    let privilege = Privilege::enable(SE_SHUTDOWN_NAME)?;
    let reason = SHTDN_REASON_MAJOR_OPERATINGSYSTEM
        | SHTDN_REASON_MINOR_RECONFIG
        | SHTDN_REASON_FLAG_PLANNED;
    // SAFETY: volanie nemá podmienky, oba údaje sú čísla.
    check_bool(unsafe { ExitWindowsEx(EWX_REBOOT, reason) })?;
    // Windows žiadosť vybavuje aj po návrate z funkcie. Právo preto ostane do konca programu.
    std::mem::forget(privilege);
    Ok(())
}
