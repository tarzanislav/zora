//! Fakty pre denník a správu pre vývojára: odkiaľ program beží, koniec skrytej časti, či sa počítač
//! medzitým vypol a čo si Windows zapísal o páde programu. Iba číta a nepotrebuje práva správcu.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::{Duration, SystemTime};

use windows_sys::Win32::Foundation::{
    ERROR_EVT_CHANNEL_NOT_FOUND, ERROR_NO_MORE_ITEMS, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows_sys::Win32::Storage::FileSystem::{
    BusTypeUsb, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, GetDriveTypeW,
};
use windows_sys::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
    EvtRender, EvtRenderEventXml,
};
use windows_sys::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, StorageDeviceProperty,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::System::WindowsProgramming::{
    DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE,
};
use windows_sys::core::{PCWSTR, w};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::system::SystemError;

use crate::computer::ask;
use crate::error::{check_bool, error, last_code, wide};
use crate::files::open_volume;
use crate::process::Process;
use crate::{power, registry};

/// Pády a zamrznutia programu Zora.exe v denníku Windows „Aplikácia“.
const CRASHES: PCWSTR =
    w!("*[System[(EventID=1000 or EventID=1002)] and EventData[Data='Zora.exe']]");

/// Koľko najnovších pádov stačí a najdlhší z nich v bajtoch.
const MAX_CRASHES: usize = 5;
const MAX_CRASH: usize = 64 * 1024;

impl Process {
    /// Počká, kým proces skončí, a vráti jeho kód.
    pub fn wait(&self) -> Result<u32, SystemError> {
        // SAFETY: proces je otvorený.
        if unsafe { WaitForSingleObject(self.handle.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
            return Err(error(last_code()));
        }
        let mut code = 0;
        // SAFETY: proces je otvorený a `code` je miesto na výsledok.
        check_bool(unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) })?;
        Ok(code)
    }
}

/// Na akom druhu disku je tento priečinok. Cestu ani názov disku nepovie.
pub fn origin(folder: &Path) -> &'static str {
    let folder = folder.to_string_lossy();
    if folder.starts_with(r"\\") {
        return "sieť";
    }
    let mut chars = folder.chars();
    let (Some(letter), Some(':')) = (chars.next(), chars.next()) else {
        return "neznáme miesto";
    };
    let Ok(root) = wide(&format!(r"{letter}:\")) else {
        return "neznáme miesto";
    };
    // SAFETY: `root` je ukončený nulou a volanie prežije.
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        DRIVE_REMOVABLE => "USB kľúč alebo karta",
        DRIVE_FIXED if is_usb(letter) => "disk cez USB",
        DRIVE_FIXED => "miestny disk",
        DRIVE_REMOTE => "sieť",
        DRIVE_CDROM => "CD alebo obraz disku",
        DRIVE_RAMDISK => "disk v pamäti",
        _ => "neznáme miesto",
    }
}

fn is_usb(letter: char) -> bool {
    let Ok(volume) = open_volume(letter) else {
        return false;
    };
    // STORAGE_PROPERTY_QUERY: čo sa pýta, ako a miesto pre iné otázky.
    let question = [StorageDeviceProperty, PropertyStandardQuery, 0].map(i32::cast_unsigned);
    // Začiatok STORAGE_DEVICE_DESCRIPTOR. Výrobca a sériové číslo sú až za ním, tie sa nečítajú.
    let mut answer = [0; 8];
    let size = ask(
        &volume,
        IOCTL_STORAGE_QUERY_PROPERTY,
        &question,
        &mut answer,
    );
    let [.., bus] = answer;
    size == Some(size_of_val(&answer)) && bus == BusTypeUsb.cast_unsigned()
}

/// Kedy sa počítač naposledy zapol. Po obyčajnom vypnutí Windows jadro iba uspí, vtedy je to skôr.
pub fn started() -> Option<SystemTime> {
    // SAFETY: volanie nemá podmienky.
    let running = unsafe { GetTickCount64() };
    SystemTime::now().checked_sub(Duration::from_millis(running))
}

/// Nastaví, že súbor smú ostatní čítať, ale kým je otvorený, nie prepísať ani zmazať.
pub fn keep_own(options: &mut OpenOptions) -> &mut OpenOptions {
    options.share_mode(FILE_SHARE_READ)
}

/// Otvorí na čítanie samotný súbor, nie cieľ odkazu, aj keď doň iný program práve píše.
pub fn open_itself(path: &Path) -> std::io::Result<File> {
    File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// Otvorený výsledok hľadania, odber alebo udalosť; zatvorí sa sám.
#[derive(Debug)]
pub(crate) struct Event(pub(crate) EVT_HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: hodnotu otvoril Windows, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { EvtClose(self.0) };
    }
}

/// Čo si Windows zapísal o páde alebo zamrznutí programu, od najnovšieho. Každý je XML od Windows aj
/// s menom počítača a cestou k programu.
pub fn crashes() -> Result<Vec<String>, SystemError> {
    // SAFETY: oba texty sú stále a ukončené nulou.
    let events = unsafe { events(w!("Application"), CRASHES) }?;
    events.iter().map(render).collect()
}

/// Najnovšie udalosti z denníka Windows, najviac toľko, koľko stačí pádov.
///
/// # Safety
/// Oba ukazovatele musia ukazovať na platný text ukončený nulou.
unsafe fn events(log: PCWSTR, question: PCWSTR) -> Result<Vec<Event>, SystemError> {
    // SAFETY: platnosť textov zaručuje volajúci.
    next(&unsafe { query(log, question) }?, MAX_CRASHES)
}

/// Otvorí hľadanie v denníku Windows, od najnovšej udalosti.
///
/// # Safety
/// Oba ukazovatele musia ukazovať na platný text ukončený nulou.
pub(crate) unsafe fn query(log: PCWSTR, question: PCWSTR) -> Result<Event, SystemError> {
    let flags = EvtQueryChannelPath | EvtQueryReverseDirection;
    // SAFETY: platnosť textov zaručuje volajúci; nulové spojenie znamená tento počítač.
    match unsafe { EvtQuery(0, log, question, flags) } {
        0 => Err(problem(last_code())),
        found => Ok(Event(found)),
    }
}

/// Chyba pri otváraní denníka udalostí. Nie každý Windows má všetky.
pub(crate) fn problem(code: u32) -> SystemError {
    match code {
        ERROR_EVT_CHANNEL_NOT_FOUND => SystemError::Other("v tomto Windows nie je".to_owned()),
        code => error(code),
    }
}

/// Ďalšie udalosti z hľadania, najviac `max`. Prázdny výsledok znamená, že viac ich nie je.
pub(crate) fn next(found: &Event, max: usize) -> Result<Vec<Event>, SystemError> {
    match fetch(found, max, 2000) {
        Err(ERROR_NO_MORE_ITEMS) => Ok(Vec::new()),
        result => result.map_err(error),
    }
}

/// Ďalšie udalosti z hľadania alebo odberu, najviac `max`. Čaká na ne najviac `patience` milisekúnd.
pub(crate) fn fetch(found: &Event, max: usize, patience: u32) -> Result<Vec<Event>, WIN32_ERROR> {
    let mut events = vec![0; max];
    let mut count = 0;
    // SAFETY: `found` je otvorený, `events` je miesto na uvedený počet výsledkov a `count` na ich
    // skutočný počet.
    let more = unsafe {
        EvtNext(
            found.0,
            events.len() as u32,
            events.as_mut_ptr(),
            patience,
            0,
            &mut count,
        )
    };
    if more == 0 {
        return Err(last_code());
    }
    Ok(events.into_iter().take(count as usize).map(Event).collect())
}

/// Či je v denníku Windows aspoň jedna taká udalosť.
///
/// # Safety
/// Oba ukazovatele musia ukazovať na platný text ukončený nulou.
pub(crate) unsafe fn has_event(log: PCWSTR, question: PCWSTR) -> Result<bool, SystemError> {
    // SAFETY: platnosť textov zaručuje volajúci.
    unsafe { events(log, question) }.map(|events| !events.is_empty())
}

/// Stav rýchleho spustenia: čo počítač vie a čo má v registri. Čo z toho Windows naozaj použije, treba
/// ešte overiť na skutočnom počítači, preto sa to iba zapisuje do správy.
pub fn fast_startup() -> String {
    let key = r"SYSTEM\CurrentControlSet\Control\Session Manager\Power";
    let value = match registry::read(Hive::LocalMachine, key, "HiberbootEnabled") {
        Ok(Some(RegistryData::Dword(number))) => number.to_string(),
        Ok(None) => "nie je".to_owned(),
        Ok(Some(_)) => "iný údaj".to_owned(),
        Err(error) => error.to_string(),
    };
    let hibernation = match power::hibernation() {
        Some((supported, file)) => {
            let yes_no = |yes| if yes { "áno" } else { "nie" };
            format!(
                "hibernáciu počítač vie: {}, jej súbor: {}",
                yes_no(supported),
                yes_no(file)
            )
        }
        None => "hibernácia: nezistené".to_owned(),
    };
    format!("{hibernation}, HiberbootEnabled: {value}")
}

/// Celá udalosť ako XML od Windows.
pub(crate) fn render(event: &Event) -> Result<String, SystemError> {
    let mut text = vec![0_u16; MAX_CRASH / 2];
    let (mut size, mut count) = (0, 0);
    // SAFETY: udalosť je otvorená, `text` je miesto na výsledok a jeho dĺžka v bajtoch je skutočná;
    // `size` a `count` sú tiež miesta na výsledok. Nulový kontext patrí k prevodu na XML.
    check_bool(unsafe {
        EvtRender(
            0,
            event.0,
            EvtRenderEventXml,
            MAX_CRASH as u32,
            text.as_mut_ptr().cast(),
            &mut size,
            &mut count,
        )
    })?;
    let text = text.split(|unit| *unit == 0).next().unwrap_or_default();
    Ok(String::from_utf16_lossy(text))
}
