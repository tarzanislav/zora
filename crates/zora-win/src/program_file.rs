//! Čo o sebe hovorí súbor programu: názov, vydavateľ a podpis. Súbor sa iba číta.

use std::ptr;

use windows_sys::Win32::Foundation::{S_OK, TRUST_E_NOSIGNATURE};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;
use zora_core::computer::name;

use crate::error::wide;

/// Najväčší opis verzie. Skutočný má niekoľko KB.
const MAX_INFO: u32 = 1024 * 1024;
/// Jazyky, v ktorých býva opis, keď si ho súbor neurčí: angličtina a neurčený jazyk.
const USUAL: [&str; 3] = ["040904b0", "040904e4", "000004b0"];

/// Cesta pre Windows, ale iba na pevnom disku tohto počítača. Sieť by mohla dlho neodpovedať
/// a dostala by prihlasovacie údaje konta.
fn local(path: &str) -> Option<Vec<u16>> {
    let mut start = path.chars();
    let drive = start.next().filter(char::is_ascii_alphabetic)?;
    if !start.as_str().starts_with(":\\") {
        return None;
    }
    let root = wide(&format!("{drive}:\\")).ok()?;
    // SAFETY: `root` je ukončený nulou.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    wide(path).ok().filter(|_| kind == DRIVE_FIXED)
}

/// Názov a vydavateľ, ako si ich do súboru napísal jeho autor.
pub(crate) fn about(path: &str) -> Option<[Option<String>; 2]> {
    let path = local(path)?;
    // SAFETY: `path` je ukončená nulou; druhý údaj Windows nepoužíva a smie byť nulový.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
    if size == 0 || size > MAX_INFO {
        return None;
    }
    let mut info = vec![0_u16; size.div_ceil(2) as usize];
    // SAFETY: `path` je ukončená nulou a `info` je miesto na výsledok, dlhé aspoň `size` bajtov.
    let done = unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) };
    if done == 0 {
        return None;
    }
    let own = part(&info, r"\VarFileInfo\Translation");
    let own = own.and_then(|own| Some(format!("{:04x}{:04x}", own.first()?, own.get(1)?)));
    let languages: Vec<&str> = own.as_deref().into_iter().chain(USUAL).collect();
    let text = |what: &str| {
        languages.iter().find_map(|language| {
            let units = part(&info, &format!(r"\StringFileInfo\{language}\{what}"))?;
            let end = units.iter().position(|unit| *unit == 0);
            name(&String::from_utf16_lossy(&units[..end?]))
        })
    };
    Some([
        text("FileDescription").or_else(|| text("ProductName")),
        text("CompanyName"),
    ])
}

/// Jedna časť opisu verzie až po koniec údajov; kde sa naozaj končí, povie nula.
fn part<'a>(info: &'a [u16], what: &str) -> Option<&'a [u16]> {
    let what = wide(what).ok()?;
    let (mut found, mut size) = (ptr::null_mut(), 0);
    // SAFETY: `info` vyplnil GetFileVersionInfoW, `what` je ukončený nulou a `found` a `size` sú
    // miesta na výsledok; všetko volanie prežije.
    let done =
        unsafe { VerQueryValueW(info.as_ptr().cast(), what.as_ptr(), &mut found, &mut size) };
    // Výsledok ukazuje dovnútra `info`; číta sa odtiaľ, takže nikdy nie za jeho koniec.
    let start = found.addr().checked_sub(info.as_ptr().addr())?;
    (done != 0 && size > 0)
        .then(|| info.get(start / 2..))
        .flatten()
}

/// Či má súbor platný podpis. Na sieť sa Windows nepýta. Súbory samotného Windows ho nemajú v sebe,
/// ale v osobitnom zozname; to sa tu nehľadá.
pub(crate) fn signature(path: &str) -> &'static str {
    let Some(path) = local(path) else {
        return "nedá sa overiť";
    };
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut verify = |data: &mut WINTRUST_DATA| {
        // SAFETY: `data` má vyplnenú dĺžku a ukazuje na `file`, a ten na cestu ukončenú nulou; všetko
        // volanie prežije. Bez okna sa Windows nikoho nepýta.
        unsafe { WinVerifyTrust(ptr::null_mut(), &mut action, ptr::from_mut(data).cast()) }
    };
    let result = verify(&mut data);
    // Uvoľní, čo si Windows pri overovaní odložil.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    verify(&mut data);
    match result {
        S_OK => "platný",
        TRUST_E_NOSIGNATURE => "v súbore nie je",
        _ => "nepotvrdil sa",
    }
}
