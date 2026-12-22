//! Tento program ako proces: hľadanie knižníc, práva, rodič a spustenie skrytej časti cez UAC.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_CANCELLED, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, DACL_SECURITY_INFORMATION, GetTokenInformation,
    SetKernelObjectSecurity, TOKEN_ACCESS_MASK, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenElevationType, TokenElevationTypeDefault, TokenUser,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSFreeMemory, WTSQuerySessionInformationW,
    WTSUserName,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_NATIVE,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::core::{PWSTR, w};
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code, wide};
use crate::security::{Descriptor, Local, copy_text, wide_path};

/// Najdlhšia cesta, akú Windows pozná.
const MAX_PATH: usize = 32 * 1024;

/// Obmedzí hľadanie knižníc na System32 a pracovný priečinok presunie tam tiež. Volá sa ako prvé:
/// vedľa programu na USB kľúči alebo v zdieľanom priečinku môže ležať podstrčená knižnica.
pub fn harden() -> Result<(), SystemError> {
    // SAFETY: volanie nemá podmienky, mení iba hľadanie knižníc v tomto procese.
    check_bool(unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) })?;
    std::env::set_current_dir(system_folder()?)
        .map_err(|error| SystemError::Other(error.to_string()))
}

fn system_folder() -> Result<PathBuf, SystemError> {
    let mut path = vec![0; MAX_PATH];
    // SAFETY: `path` je miesto na výsledok a jeho dĺžka je skutočná.
    let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), MAX_PATH as u32) };
    match path.get(..length as usize) {
        Some(path) if !path.is_empty() => Ok(String::from_utf16_lossy(path).into()),
        _ => Err(error(last_code())),
    }
}

/// Oprávnenia tohto procesu.
pub(crate) fn open_token(access: TOKEN_ACCESS_MASK) -> Result<OwnedHandle, SystemError> {
    // SAFETY: volanie nemá podmienky; vracia stálu značku tohto programu, nezatvára sa.
    let process = unsafe { GetCurrentProcess() };
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `process` je platný a `token` je miesto na výsledok.
    check_bool(unsafe { OpenProcessToken(process, access, &mut token) })?;
    // SAFETY: token je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// Údaj o oprávneniach dlhý najviac `T`. Môže obsahovať ukazovatele do seba samého, preto má stále
/// miesto v pamäti.
fn token_information<T: Default>(kind: TOKEN_INFORMATION_CLASS) -> Result<Box<T>, SystemError> {
    let token = open_token(TOKEN_QUERY)?;
    let mut data = Box::<T>::default();
    let mut needed = 0;
    // SAFETY: token je otvorený, `data` je miesto na výsledok a jeho dĺžka je skutočná.
    check_bool(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            kind,
            (&raw mut *data).cast(),
            size_of::<T>() as u32,
            &mut needed,
        )
    })?;
    Ok(data)
}

/// S akými právami ZORA beží.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rights {
    /// Bez práv správcu, pod kontom, ktoré je prihlásené. Takto má byť spustená.
    Ordinary,
    /// Bez práv správcu, ale pod iným kontom, než ktoré je prihlásené.
    OtherAccount,
    /// Niekto zvolil „Spustiť ako správca“.
    Elevated,
    /// Konto má práva správcu stále: UAC je vypnuté alebo ide o vstavaného správcu.
    AlwaysElevated,
}

/// Zistí, s akými právami program beží.
pub fn rights() -> Result<Rights, SystemError> {
    if *token_information::<u32>(TokenElevation)? != 0 {
        let kind = token_information::<i32>(TokenElevationType)?;
        return Ok(if *kind == TokenElevationTypeDefault {
            Rights::AlwaysElevated
        } else {
            Rights::Elevated
        });
    }
    // Porovnávajú sa iba mená. Rovnaké meno v dvoch doménach sa tak nerozozná, zato sa nikdy
    // nepreskočia voľby konta tomu, kto je prihlásený správne. Relácia bez človeka meno nemá a kde
    // sa meno zistiť nedá, tam niet dôvodu na podozrenie.
    let logged_in = session_user().unwrap_or_default();
    Ok(
        if logged_in.is_empty() || logged_in.to_lowercase() == user_name()?.to_lowercase() {
            Rights::Ordinary
        } else {
            Rights::OtherAccount
        },
    )
}

/// Meno konta, ktoré je prihlásené pri tejto obrazovke.
fn session_user() -> Result<String, SystemError> {
    let mut text: PWSTR = ptr::null_mut();
    let mut size = 0;
    // SAFETY: `text` a `size` sú miesta na výsledok; ostatné sú konštanty pre tento počítač
    // a túto reláciu.
    check_bool(unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSUserName,
            &mut text,
            &mut size,
        )
    })?;
    // SAFETY: po úspechu je `text` platný text ukončený nulou.
    let name = unsafe { copy_text(text) };
    // SAFETY: text pridelila predošlá funkcia a uvoľňuje sa raz.
    unsafe { WTSFreeMemory(text.cast()) };
    Ok(name.to_string_lossy().into_owned())
}

/// Meno konta, pod ktorým program beží.
fn user_name() -> Result<String, SystemError> {
    let mut name = [0; 257];
    let mut size = name.len() as u32;
    // SAFETY: `name` je miesto na výsledok a `size` jeho skutočná dĺžka.
    check_bool(unsafe { GetUserNameW(name.as_mut_ptr(), &mut size) })?;
    // `size` počíta aj ukončovaciu nulu
    let name = name.get(..(size as usize).saturating_sub(1));
    Ok(String::from_utf16_lossy(name.unwrap_or_default()))
}

/// SID konta, pod ktorým program beží.
pub fn account_sid() -> Result<String, SystemError> {
    /// Miesto na štruktúru aj SID za ňou (najviac 68 bajtov), zarovnané pre ukazovateľ.
    #[derive(Default)]
    #[repr(C)]
    struct User {
        user: TOKEN_USER,
        sid: [u64; 9],
    }
    let data = token_information::<User>(TokenUser)?;
    let mut text: PWSTR = ptr::null_mut();
    // SAFETY: SID vyplnil Windows a ukazuje do `data`, ktoré volanie prežije; `text` je miesto na
    // výsledok.
    check_bool(unsafe { ConvertSidToStringSidW(data.user.User.Sid, &mut text) })?;
    let text = Local(text);
    // SAFETY: po úspechu je `text` platný text ukončený nulou.
    Ok(unsafe { copy_text(text.0) }.to_string_lossy().into_owned())
}

/// Či má program naozaj práva skupiny Administrators, nie iba konto, ktoré do nej patrí.
pub fn is_administrator() -> Result<bool, SystemError> {
    let mut sid = [0_u64; 9];
    let mut size = size_of_val(&sid) as u32;
    // SAFETY: `sid` je miesto na výsledok a `size` jeho skutočná dĺžka; doménu táto skupina nemá.
    check_bool(unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            ptr::null_mut(),
            sid.as_mut_ptr().cast(),
            &mut size,
        )
    })?;
    let mut member = 0;
    // SAFETY: nulový token znamená tento program, `sid` vyplnil Windows a `member` je miesto na
    // výsledok.
    check_bool(unsafe {
        CheckTokenMembership(ptr::null_mut(), sid.as_mut_ptr().cast(), &mut member)
    })?;
    Ok(member != 0)
}

/// Dovolí správcom zistiť, ktorý súbor je tento proces, a nič viac.
///
/// Skrytá časť môže bežať pod iným kontom správcu a bez tohto by svojho rodiča neoverila. Konto
/// a systém si ponechajú všetky práva, ktoré na proces mali.
pub fn let_administrators_identify() -> Result<(), SystemError> {
    let account = account_sid()?;
    let descriptor = Descriptor::new(&format!(
        "D:(A;;0x1fffff;;;SY)(A;;0x1fffff;;;{account})(A;;{PROCESS_QUERY_LIMITED_INFORMATION:#x};;;BA)"
    ))?;
    // SAFETY: volanie nemá podmienky; vracia stálu značku tohto programu, nezatvára sa.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `process` je platný a `descriptor` vyplnil Windows a volanie prežije.
    check_bool(unsafe {
        SetKernelObjectSecurity(process, DACL_SECURITY_INFORMATION, descriptor.as_ptr())
    })
}

/// Číslo procesu, ktorý tento spustil. Pri spustení cez UAC je ním ten, kto oň požiadal.
pub(crate) fn parent() -> Result<u32, SystemError> {
    // SAFETY: volanie nemá podmienky.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(error(last_code()));
    }
    // SAFETY: zoznam je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: zoznam je otvorený a `entry` má vyplnenú vlastnú dĺžku.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        if entry.th32ProcessID == std::process::id() {
            return Ok(entry.th32ParentProcessID);
        }
        // SAFETY: ako vyššie.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Err(SystemError::Other("proces nemá záznam".to_owned()))
}

/// Či proces s týmto číslom beží z toho istého súboru ako tento.
pub(crate) fn is_same_program(id: u32) -> Result<bool, SystemError> {
    // SAFETY: volanie nemá podmienky; vracia stálu značku tohto programu, nezatvára sa.
    let own = image(unsafe { GetCurrentProcess() })?;
    // SAFETY: volanie nemá podmienky, na neznáme číslo odpovie chybou.
    let other = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if other.is_null() {
        return Err(error(last_code()));
    }
    // SAFETY: proces je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let other = unsafe { OwnedHandle::from_raw_handle(other) };
    let other = image(other.as_raw_handle())?;
    if own.to_lowercase() == other.to_lowercase() {
        return Ok(true);
    }
    // Cesta v sieti sa neotvára: cudzí server by tak dostal prihlásenie správcu.
    if own.starts_with(NETWORK) || other.starts_with(NETWORK) {
        return Ok(false);
    }
    // Ten istý súbor môže mať aj krátke meno (8.3); skutočnú cestu povie až otvorenie.
    let path = |name: &str| {
        let path = Path::new(r"\\?\GLOBALROOT").join(name.trim_start_matches('\\'));
        path.canonicalize()
            .map_err(|error| SystemError::Other(error.to_string()))
    };
    Ok(path(&own)? == path(&other)?)
}

/// Začiatok vnútorného názvu každého súboru v sieti.
const NETWORK: &str = r"\Device\Mup\";

/// Súbor procesu pod názvom, ktorý používa jadro Windows. Nezávisí od písmen diskov, ktoré môže
/// mať každé konto iné.
fn image(process: HANDLE) -> Result<String, SystemError> {
    let mut name = vec![0; MAX_PATH];
    let mut size = MAX_PATH as u32;
    // SAFETY: proces je otvorený s právom na túto otázku, `name` je miesto na výsledok a `size`
    // jeho skutočná dĺžka.
    check_bool(unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_NATIVE, name.as_mut_ptr(), &mut size)
    })?;
    let name = String::from_utf16(name.get(..size as usize).unwrap_or_default())
        .map_err(|_| SystemError::UnexpectedType)?;
    Ok(match name.strip_prefix(NETWORK) {
        // Pripojený sieťový disk pridá pred server časti začínajúce sa bodkočiarkou.
        Some(rest) => {
            let parts: Vec<&str> = rest.split('\\').filter(|p| !p.starts_with(';')).collect();
            format!("{NETWORK}{}", parts.join("\\"))
        }
        None => name,
    })
}

/// Spustený proces. Kým hodnota žije, jeho číslo nemôže dostať iný.
#[derive(Debug)]
pub struct Process {
    pub(crate) handle: OwnedHandle,
    pub(crate) id: u32,
}

/// Spustí program s právami správcu a bez okna. `None` znamená, že ich človek nepotvrdil.
///
/// Volanie čaká, kým človek na otázku Windows odpovie.
pub fn launch_elevated(program: &Path, parameters: &str) -> Result<Option<Process>, SystemError> {
    let _com = Com::start();
    let program = wide_path(program.as_os_str())?;
    let parameters = wide(parameters)?;
    let folder = wide_path(system_folder()?.as_os_str())?;
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: program.as_ptr(),
        lpParameters: parameters.as_ptr(),
        lpDirectory: folder.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: `info` má vyplnenú vlastnú dĺžku a jej texty sú ukončené nulou a volanie prežijú.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return match last_code() {
            ERROR_CANCELLED => Ok(None),
            code => Err(error(code)),
        };
    }
    if info.hProcess.is_null() {
        return Err(SystemError::Other(
            "Windows neoznámil, čo spustil".to_owned(),
        ));
    }
    // SAFETY: pri SEE_MASK_NOCLOSEPROCESS patrí proces volajúcemu a zatvára sa cez CloseHandle.
    let handle = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    // SAFETY: proces je otvorený.
    match unsafe { GetProcessId(handle.as_raw_handle()) } {
        0 => Err(error(last_code())),
        id => Ok(Some(Process { handle, id })),
    }
}

/// Pripravené rozhranie COM. Spúšťanie programov ho podľa Microsoftu môže potrebovať.
struct Com;

impl Com {
    /// `None`, keď ho vlákno už má pripravené iným spôsobom; vtedy sa nesmie ani ukončiť.
    fn start() -> Option<Self> {
        // SAFETY: prvý ukazovateľ má byť nulový; po úspechu volanie vyváži `Drop`.
        let result =
            unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED.cast_unsigned()) };
        (result >= 0).then_some(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: vyvažuje úspešné CoInitializeEx v tom istom vlákne; hodnota ho neopustí.
        unsafe { CoUninitialize() };
    }
}
