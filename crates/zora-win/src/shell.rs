//! Ukázanie súboru v Prieskumníkovi, miesta v Nastaveniach a stránky s vydaniami.

use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::S_OK;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    ILCreateFromPathW, ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHOpenFolderAndSelectItems, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::w;
use zora_core::audit::Page;
use zora_core::release::SITE;
use zora_core::system::SystemError;

use crate::error::{check_bool, wide};
use crate::process::{Com, Rights, rights};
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

/// Otvorí miesto v Nastaveniach Windows.
pub fn open_settings(page: Page) -> Result<(), SystemError> {
    open(match page {
        Page::OptionalUpdates => "ms-settings:windowsupdate-optionalupdates",
        Page::Storage => "ms-settings:storagesense",
        Page::StartupApps => "ms-settings:startupapps",
        Page::DefaultChrome => "ms-settings:defaultapps?registeredAppMachine=Google%20Chrome",
        Page::DefaultEdge => "ms-settings:defaultapps?registeredAppMachine=Microsoft%20Edge",
        // Firefox sa Windowsu hlási aj s kódom svojho priečinka v Program Files.
        Page::DefaultFirefox => {
            "ms-settings:defaultapps?registeredAppMachine=Firefox-308046B0AF4A39CB"
        }
    })
}

/// Otvorí v prehliadači stránku posledného vydania ZORY.
pub fn open_release() -> Result<(), SystemError> {
    open(&format!("{SITE}/latest"))
}

/// Otvorí adresu. Iné než tie vyššie ZORA neotvára.
///
/// S právami správcu to odmietne: ktorý program adresu otvorí, si konto vie zmeniť samo a dostal by
/// ich aj ten.
fn open(address: &str) -> Result<(), SystemError> {
    if !matches!(rights()?, Rights::Ordinary | Rights::OtherAccount) {
        return Err(SystemError::Other(
            "ZORA beží s právami správcu, preto Nastavenia ani prehliadač sama neotvára".to_owned(),
        ));
    }
    let address = wide(address)?;
    let _com = Com::start();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: address.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: `info` má vyplnenú vlastnú dĺžku, jej texty sú ukončené nulou a volanie prežijú.
    check_bool(unsafe { ShellExecuteExW(&mut info) })
}
