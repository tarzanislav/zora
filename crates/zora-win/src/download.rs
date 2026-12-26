//! Stiahnutie jedného súboru cez Windows (WinHTTP), iba cez https. Beží bez práv správcu.
//!
//! Rozhoduje dĺžka a odtlačok zo zoznamu programov, podpis súboru alebo podpis zoznamu verzií, nie to, čo
//! tvrdí server.
//! Meno, heslo ani cookies sa neposielajú, server sa dozvie iba názov ZORA a jej verziu.

use std::ffi::c_void;
use std::io::Write;
use std::ops::RangeInclusive;
use std::ptr;

use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_REDIRECT_FAILED, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows_sys::Win32::System::Power::{ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::core::{BOOL, w};

use crate::error::{last_code, wide};

/// Najdlhšie čakanie na jednu odpoveď siete v milisekundách; na malý súbor sa čaká kratšie.
const WAIT: i32 = 30_000;
const SHORT_WAIT: i32 = 10_000;

/// Ako sa ZORA predstaví serveru.
const AGENT: &str = concat!("ZORA/", env!("CARGO_PKG_VERSION"));

/// Spojenie alebo jeho časť; zatvorí sa samo.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: hodnotu vrátil WinHTTP, patrí iba nám a zatvára sa raz.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() {
            return Err(problem());
        }
        Ok(Self(handle))
    }

    fn set(&self, option: u32, value: u32) -> Result<(), String> {
        // SAFETY: spojenie je otvorené a `value` je číslo s presne uvedenou dĺžkou.
        check(unsafe { WinHttpSetOption(self.0, option, (&raw const value).cast(), 4) })
    }

    /// Číslo z hlavičky odpovede; `None`, keď ho server neposlal.
    fn number(&self, what: u32) -> Option<u32> {
        let (mut number, mut size) = (0_u32, 4);
        // SAFETY: odpoveď je prijatá, `number` je miesto na číslo a `size` jeho skutočná dĺžka; názov
        // a poradie hlavičky netreba, tie ukazovatele smú byť nulové.
        let known = unsafe {
            WinHttpQueryHeaders(
                self.0,
                what | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                (&raw mut number).cast(),
                &mut size,
                ptr::null_mut(),
            )
        };
        (known != 0).then_some(number)
    }
}

/// Kam smie server žiadosť presmerovať.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redirect {
    /// Na hociktorú adresu https.
    Https,
    /// Nikam.
    Never,
}

/// Stiahne `path` zo servera `host` do `out`. Dĺžka musí byť v rozsahu `size`. `progress` dostáva počet
/// prijatých bajtov a vráti, či pokračovať.
pub fn download(
    host: &str,
    path: &str,
    size: RangeInclusive<u64>,
    redirect: Redirect,
    out: &mut dyn Write,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), String> {
    fetch(host, path, size, redirect, WAIT, out, progress)
}

/// Stiahne malý súbor, ktorého dĺžku ZORA vopred nepozná, najviac však `max` bajtov.
pub fn download_small(
    host: &str,
    path: &str,
    max: usize,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<Vec<u8>, String> {
    let mut content = Vec::new();
    fetch(
        host,
        path,
        0..=max as u64,
        Redirect::Https,
        SHORT_WAIT,
        &mut content,
        progress,
    )?;
    Ok(content)
}

/// Stiahne súbor, ktorého dĺžka je v tomto rozsahu; `wait` je najdlhšie čakanie na jednu odpoveď.
fn fetch(
    host: &str,
    path: &str,
    size: RangeInclusive<u64>,
    redirect: Redirect,
    wait: i32,
    out: &mut dyn Write,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), String> {
    let text = |text: &str| wide(text).map_err(|error| error.to_string());
    let (host, path, agent) = (text(host)?, text(path)?, text(AGENT)?);
    // SAFETY: názov je ukončený nulou; server proxy určí Windows, preto sú ukazovatele nulové.
    let session = Handle::new(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    })?;
    // SAFETY: spojenie je otvorené, ostatné sú čísla.
    check(unsafe { WinHttpSetTimeouts(session.0, wait, wait, wait, wait) })?;
    // SAFETY: spojenie je otvorené a `host` je ukončený nulou.
    let server = Handle::new(unsafe {
        WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0)
    })?;
    // SAFETY: spojenie je otvorené a `path` je ukončená nulou; nulové ukazovatele znamenajú bežnú
    // verziu HTTP, žiadnu predošlú stránku a akýkoľvek druh obsahu.
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            server.0,
            w!("GET"),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    })?;
    let policy = match redirect {
        Redirect::Https => WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
        Redirect::Never => WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    };
    request.set(WINHTTP_OPTION_REDIRECT_POLICY, policy)?;
    request.set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)?;
    // Údajmi prihláseného konta sa server nikdy neoverí.
    request.set(
        WINHTTP_OPTION_AUTOLOGON_POLICY,
        WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
    )?;
    // SAFETY: požiadavka je otvorená, hlavičky ani telo nemá.
    check(unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) })?;
    // SAFETY: požiadavka je odoslaná; druhý ukazovateľ má byť nulový.
    check(unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) })?;
    match request.number(WINHTTP_QUERY_STATUS_CODE) {
        Some(200) => {}
        Some(code @ 300..400) => {
            return Err(format!("server presmeroval inam, než smie ({code})"));
        }
        code => {
            let code = code.unwrap_or_default();
            return Err(format!("súbor na serveri nie je (odpoveď {code})"));
        }
    }
    let other = || "server má súbor inej dĺžky, než má mať".to_owned();
    let announced = request.number(WINHTTP_QUERY_CONTENT_LENGTH);
    if announced.is_some_and(|length| !size.contains(&u64::from(length))) {
        return Err(other());
    }
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut received = 0;
    loop {
        // SAFETY: volanie nemá podmienky. Počítač, pri ktorom nikto nesedí, by inak uprostred zaspal.
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
        let mut count = 0;
        // SAFETY: odpoveď je prijatá, `buffer` je miesto s presne uvedenou dĺžkou a `count` miesto na
        // výsledok.
        check(unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
            )
        })?;
        let part = buffer.get(..count as usize).unwrap_or_default();
        if part.is_empty() {
            break;
        }
        received += part.len() as u64;
        if received > *size.end() {
            return Err(other());
        }
        out.write_all(part).map_err(|error| error.to_string())?;
        if !progress(received) {
            return Err("sťahovanie niekto zrušil".to_owned());
        }
    }
    if size.contains(&received) {
        Ok(())
    } else {
        Err("spojenie sa skončilo skôr, než prišiel celý súbor".to_owned())
    }
}

fn check(result: BOOL) -> Result<(), String> {
    if result == 0 { Err(problem()) } else { Ok(()) }
}

/// Čo sa stalo pri poslednom volaní. Chyby siete Windows inak neopíše.
fn problem() -> String {
    match last_code() {
        ERROR_WINHTTP_NAME_NOT_RESOLVED => {
            "server sa nenašiel; skontroluj, či je počítač na internete".to_owned()
        }
        ERROR_WINHTTP_TIMEOUT | ERROR_WINHTTP_CANNOT_CONNECT => "server neodpovedá".to_owned(),
        ERROR_WINHTTP_CONNECTION_ERROR => "spojenie so serverom sa prerušilo".to_owned(),
        ERROR_WINHTTP_SECURE_FAILURE => {
            "server sa nepreukázal dôveryhodným certifikátom".to_owned()
        }
        ERROR_WINHTTP_REDIRECT_FAILED => "server presmeroval inam, než smie".to_owned(),
        code => format!("sieť hlási chybu {code}"),
    }
}
