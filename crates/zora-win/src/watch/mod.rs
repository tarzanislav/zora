//! Čo číta Dohľad: denníky udalostí Windows, procesy, služby, register, naplánované úlohy a drobné fakty
//! o počítači. Iba číta a nepotrebuje práva správcu.
//!
//! Čo z toho sa smie zapísať a ako, rozhoduje `zora-watch`; tu sa nič nečistí.

mod events;
mod places;
mod processes;
mod registry;
mod tasks;

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::core::w;
use zora_core::system::SystemError;

pub use crate::installed::{Listed, all as installed};
pub use crate::service::{Overview, all as services};
pub use events::{Subscription, history, subscribe};
pub use places::{
    account_folders, has_pending_renames, is_protected, power_plan, smart_app_control,
    waits_for_restart, windows_disk, zone,
};
pub use processes::{Load, Open, Running, Usage, list as processes, load, responds};
pub use registry::{About, subkeys, values};
pub use tasks::{Task, list as tasks};

use crate::error::{error, last_code};

/// Miesto pre jediný Dohľad v relácii. Uvoľní sa s hodnotou alebo s koncom programu, aj keď spadne.
#[derive(Debug)]
pub struct Place(#[allow(dead_code)] OwnedHandle);

impl Place {
    /// Zaberie miesto. Keď ho má iný Dohľad, čaká naň najviac `patience`; `None` znamená, že sa nedočkal.
    pub fn take(patience: Duration) -> Result<Option<Self>, SystemError> {
        // SAFETY: názov je stály a ukončený nulou, nulové zabezpečenie je bežné a miesto sa hneď neberie.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, w!(r"Local\Zora-dohlad")) };
        if handle.is_null() {
            return Err(error(last_code()));
        }
        // SAFETY: zámok je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
        let own = unsafe { OwnedHandle::from_raw_handle(handle) };
        let patience = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: zámok je otvorený.
        let result = unsafe { WaitForSingleObject(own.as_raw_handle(), patience) };
        // Opustený ostal po Dohľade, ktorý niekto ukončil násilím.
        Ok(matches!(result, WAIT_OBJECT_0 | WAIT_ABANDONED).then_some(Self(own)))
    }
}
