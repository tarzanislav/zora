//! Či pri programe môže niekto sedieť.

use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

/// Či program beží tam, kde môže sedieť človek. V relácii 0 sú iba služby a úlohy na pozadí, otázku
/// Windows by tam nikto neuvidel.
pub fn has_screen() -> bool {
    let mut session = 0;
    // SAFETY: `session` je miesto na výsledok a číslo procesu je naše vlastné.
    let known = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    known != 0 && session != 0
}
