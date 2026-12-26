//! Overenie podpisu Authenticode cez Windows (WinTrust). Súbor sa iba číta.

use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4, WTD_REVOKE_NONE,
    WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WinVerifyTrust,
};
use windows_sys::core::GUID;

/// Čo sa má overiť.
pub(crate) struct Subject<'a> {
    /// Cesta k súboru ukončená nulou.
    pub path: &'a [u16],
    /// Ten istý súbor, už otvorený; nulový, keď si ho má otvoriť Windows.
    pub file: HANDLE,
    /// Druh súboru. Bez neho ho Windows uhádne podľa obsahu.
    pub kind: Option<GUID>,
    /// Či sa Windows na internete opýta, alebo iba podľa toho, čo už vie: na odvolané certifikáty
    /// a na certifikáty, ktoré mu chýbajú.
    pub online: bool,
}

/// Overí podpis. `read` dostane výsledok od Windows a miesto s podrobnosťami o podpise, ktoré platí iba
/// počas volania.
pub(crate) fn verify<T>(subject: &Subject<'_>, read: impl FnOnce(i32, HANDLE) -> T) -> T {
    debug_assert_eq!(subject.path.last(), Some(&0));
    let mut kind = subject.kind;
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: subject.path.as_ptr(),
        hFile: subject.file,
        pgKnownSubject: kind.as_mut().map_or(ptr::null_mut(), ptr::from_mut),
    };
    let (revocation, network) = if subject.online {
        (WTD_REVOKE_WHOLECHAIN, 0)
    } else {
        (WTD_REVOKE_NONE, WTD_CACHE_ONLY_URL_RETRIEVAL)
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: revocation,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: network | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut ask = |data: &mut WINTRUST_DATA| {
        // SAFETY: `data` má vyplnenú dĺžku a ukazuje na `file`, a ten na cestu ukončenú nulou, otvorený
        // súbor a jeho druh; všetko volanie prežije. Bez okna sa Windows nikoho nepýta.
        unsafe { WinVerifyTrust(ptr::null_mut(), &mut action, ptr::from_mut(data).cast()) }
    };
    let result = ask(&mut data);
    let answer = read(result, data.hWVTStateData);
    // Uvoľní, čo si Windows pri overovaní odložil.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    ask(&mut data);
    answer
}
