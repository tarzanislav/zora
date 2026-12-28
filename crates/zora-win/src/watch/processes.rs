//! Procesy: zoznam, koniec, spotreba, práva a či okno odpovedá. Príkazový riadok sa nečíta nikdy.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, ERROR_TIMEOUT, FILETIME, HWND, LPARAM};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessIoCounters, GetProcessTimes, GetSystemTimes, IO_COUNTERS,
    OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_NULL,
};
use windows_sys::core::BOOL;
use zora_core::system::SystemError;

use crate::error::{error, last_code};
use crate::names::UNIX_EPOCH_TICKS;
use crate::process;

/// Kód procesu, ktorý ešte beží.
const STILL_ACTIVE: u32 = 259;
/// Najdlhšia cesta, aká sa číta.
const MAX_PATH: usize = 1024;

/// Jeden proces zo zoznamu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    /// Číslo.
    pub id: u32,
    /// Číslo toho, kto ho spustil. Mohol už skončiť a číslo mohol dostať iný.
    pub parent: u32,
    /// Názov súboru bez cesty.
    pub name: String,
}

/// Všetky procesy okrem nečinnosti procesora.
pub fn list() -> Result<Vec<Running>, SystemError> {
    let all = process::processes()?.into_iter();
    // Skončený proces, ktorý má ešte niekto otvorený, vlákna už nemá.
    let alive = all.filter(|entry| entry.th32ProcessID != 0 && entry.cntThreads > 0);
    let own = alive.map(|entry| {
        let name = entry.szExeFile.split(|unit| *unit == 0).next();
        Running {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(name.unwrap_or_default()),
        }
    });
    Ok(own.collect())
}

/// Čas a spotreba procesu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Kedy sa spustil, v milisekundách od roku 1970.
    pub started: u64,
    /// Kedy skončil; pri bežiacom nula.
    pub ended: u64,
    /// Koľko milisekúnd zamestnal procesor.
    pub cpu: u64,
    /// Pamäť, ktorú má iba on, v bajtoch.
    pub memory: u64,
    /// Koľko bajtov zapísal, na disk aj inam.
    pub written: u64,
}

/// Proces otvorený iba na otázky. Kým hodnota žije, jeho číslo nemôže dostať iný.
#[derive(Debug)]
pub struct Open(OwnedHandle);

impl Open {
    /// Otvorí proces. Procesy iných kont a služby Windows bežnému kontu otvoriť nemusí.
    pub fn new(id: u32) -> Result<Self, SystemError> {
        // SAFETY: volanie nemá podmienky, neplatné číslo Windows odmietne.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
        if handle.is_null() {
            return Err(error(last_code()));
        }
        // SAFETY: proces je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    /// Súbor, z ktorého beží.
    pub fn file(&self) -> Option<PathBuf> {
        let mut path = [0; MAX_PATH];
        let mut size = path.len() as u32;
        // SAFETY: proces je otvorený, `path` je miesto na výsledok a `size` jeho skutočná dĺžka.
        let done = unsafe {
            QueryFullProcessImageNameW(
                self.0.as_raw_handle(),
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &mut size,
            )
        };
        let path = path.get(..size as usize).filter(|_| done != 0)?;
        Some(OsString::from_wide(path).into())
    }

    /// Kód, s ktorým skončil; `None`, kým beží.
    pub fn code(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: proces je otvorený a `code` je miesto na výsledok.
        let done = unsafe { GetExitCodeProcess(self.0.as_raw_handle(), &mut code) };
        (done != 0 && code != STILL_ACTIVE).then_some(code)
    }

    /// Či má práva správcu. `None`, keď to Windows bežnému kontu nepovie; tak je to práve pri procesoch,
    /// ktoré ich majú.
    pub fn is_elevated(&self) -> Option<bool> {
        let mut token = ptr::null_mut();
        // SAFETY: proces je otvorený a `token` je miesto na výsledok.
        if unsafe { OpenProcessToken(self.0.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        // SAFETY: token je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut elevation = TOKEN_ELEVATION::default();
        let mut needed = 0;
        // SAFETY: token je otvorený, `elevation` je miesto na výsledok a dĺžka je jeho veľkosť.
        let done = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&raw mut elevation).cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut needed,
            )
        };
        (done != 0).then_some(elevation.TokenIsElevated != 0)
    }

    /// Spotreba. Po skončení procesu platia časy a procesor, pamäť je nula.
    pub fn usage(&self) -> Option<Usage> {
        let [mut started, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: proces je otvorený a ostatné sú miesta na výsledok.
        let done = unsafe {
            GetProcessTimes(
                self.0.as_raw_handle(),
                &mut started,
                &mut ended,
                &mut kernel,
                &mut user,
            )
        };
        (done != 0).then(|| Usage {
            started: since_1970(started),
            ended: since_1970(ended),
            cpu: (ticks(kernel) + ticks(user)) / 10_000,
            memory: self.memory().unwrap_or_default(),
            written: self.written().unwrap_or_default(),
        })
    }

    fn memory(&self) -> Option<u64> {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&counters) as u32;
        // SAFETY: proces je otvorený, `counters` je miesto na výsledok a `size` jeho skutočná dĺžka, podľa
        // ktorej Windows spozná dlhšiu podobu štruktúry.
        let done = unsafe {
            K32GetProcessMemoryInfo(self.0.as_raw_handle(), (&raw mut counters).cast(), size)
        };
        (done != 0).then_some(counters.PrivateUsage as u64)
    }

    fn written(&self) -> Option<u64> {
        let mut counters = IO_COUNTERS::default();
        // SAFETY: proces je otvorený a `counters` je miesto na výsledok.
        let done = unsafe { GetProcessIoCounters(self.0.as_raw_handle(), &mut counters) };
        (done != 0).then_some(counters.WriteTransferCount)
    }
}

/// Stovky nanosekúnd.
fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

fn since_1970(time: FILETIME) -> u64 {
    ticks(time).saturating_sub(UNIX_EPOCH_TICKS) / 10_000
}

/// Zaťaženie celého počítača.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Load {
    /// Čas všetkých jadier spolu, v milisekundách.
    pub total: u64,
    /// Koľko z neho nemali čo robiť.
    pub idle: u64,
    /// Voľná pamäť v bajtoch.
    pub free_memory: u64,
}

/// Zaťaženie od štartu Windows; ktorá časť je nová, povie rozdiel dvoch volaní.
pub fn load() -> Option<Load> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: všetky tri sú miesta na výsledok.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `memory` má vyplnenú vlastnú dĺžku a je miestom na výsledok.
    let known = unsafe { GlobalMemoryStatusEx(&mut memory) } != 0;
    known.then(|| Load {
        // Nečinnosť je už v čase jadra Windows.
        total: (ticks(kernel) + ticks(user)) / 10_000,
        idle: ticks(idle) / 10_000,
        free_memory: memory.ullAvailPhys,
    })
}

/// Či okná procesu do `limit` odpovedajú. `None`, keď proces viditeľné okno nemá alebo sa ho opýtať
/// nedá. Správa, ktorou sa pýta, v okne nič neurobí.
pub fn responds(process: u32, limit: Duration) -> Option<bool> {
    let mut search = (process, Vec::<HWND>::new());
    // SAFETY: `collect` dostane ukazovateľ na `search`, ktorý volanie prežije; volá sa iba počas neho
    // a v tomto vlákne.
    unsafe {
        EnumWindows(
            Some(collect),
            (&raw mut search).expose_provenance().cast_signed(),
        )
    };
    let limit = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
    let mut answers = search.1.into_iter().filter_map(|window| {
        let mut answer = 0;
        // SAFETY: správa nenesie žiadny údaj, `answer` je miesto na výsledok a okno, ktoré medzitým
        // zmizlo, Windows odmietne.
        let done = unsafe {
            SendMessageTimeoutW(window, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, limit, &mut answer)
        };
        if done != 0 {
            return Some(true);
        }
        matches!(last_code(), ERROR_TIMEOUT | ERROR_SUCCESS).then_some(false)
    });
    let first = answers.next()?;
    Some(first && answers.all(|answer| answer))
}

/// Pridá viditeľné okno hľadaného procesu.
///
/// # Safety
/// `search` musí byť ukazovateľ na dvojicu z [`responds`], s ktorou sa počas volania nerobí nič iné.
unsafe extern "system" fn collect(window: HWND, search: LPARAM) -> BOOL {
    let search = ptr::with_exposed_provenance_mut::<(u32, Vec<HWND>)>(search.cast_unsigned());
    // SAFETY: platnosť ukazovateľa zaručuje volajúci.
    let (process, windows) = unsafe { &mut *search };
    let mut owner = 0;
    // SAFETY: `owner` je miesto na výsledok; okno určil Windows.
    unsafe { GetWindowThreadProcessId(window, &mut owner) };
    // SAFETY: okno určil Windows.
    if owner == *process && unsafe { IsWindowVisible(window) } != 0 {
        windows.push(window);
    }
    1
}
