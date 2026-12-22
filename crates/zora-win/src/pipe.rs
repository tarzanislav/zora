//! Pomenovaný kanál medzi oknom a skrytou časťou. Každé čakanie má časový limit.

use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ,
    FILE_WRITE_DATA, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, NAMED_PIPE_MODE, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
use windows_sys::core::BOOL;
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code, wide};
use crate::process::{Process, account_sid, parent};
use crate::security::Descriptor;

/// Koľko bajtov kanál podrží, kým ich druhá strana neprečíta.
const BUFFER: u32 = 64 * 1024;

/// Čítanie a zápis údajov, bez práva vytvoriť ďalšiu inštanciu kanála alebo mu zmeniť práva.
pub(crate) const CLIENT_ACCESS: u32 = FILE_GENERIC_READ | FILE_WRITE_DATA;

/// Celý názov kanála. Prijme iba kľúč z [`crate::security::random_key`], takže sa ním nedá ukázať
/// na súbor ani na iný počítač.
fn name(key: &str) -> Result<Vec<u16>, SystemError> {
    let digits = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if key.len() != 64 || !key.bytes().all(digits) {
        return Err(SystemError::Other("kľúč kanála je neplatný".to_owned()));
    }
    wide(&format!(r"\\.\pipe\zora-{key}"))
}

fn own(handle: HANDLE) -> Result<OwnedHandle, u32> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(last_code());
    }
    // SAFETY: volajúci odovzdáva práve otvorený deskriptor, ktorý patrí iba jemu a zatvára sa cez
    // CloseHandle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Pripojený kanál.
#[derive(Debug)]
pub struct Pipe {
    pub(crate) handle: OwnedHandle,
    /// Oznámi, že sa čítanie alebo zápis skončili. Naraz beží najviac jedno.
    done: OwnedHandle,
    deadline: Instant,
}

impl Pipe {
    fn new(handle: OwnedHandle, time: Duration) -> Result<Self, SystemError> {
        // SAFETY: nulové ukazovatele znamenajú predvolené zabezpečenie a udalosť bez názvu.
        let done = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        Ok(Self {
            handle,
            done: own(done).map_err(error)?,
            deadline: Instant::now() + time,
        })
    }

    /// Odteraz musí všetko dokopy skončiť do `time`.
    pub fn set_limit(&mut self, time: Duration) {
        self.deadline = Instant::now() + time;
    }

    fn operation(&self) -> OVERLAPPED {
        OVERLAPPED {
            hEvent: self.done.as_raw_handle(),
            ..Default::default()
        }
    }

    /// Dokončí začaté volanie a vráti počet bajtov. Čaká najviac po časový limit alebo kým neskončí
    /// `process`; potom volanie zruší. Vždy sa vráti, až keď s `operation` a s údajmi volania
    /// Windows skončil, takže môžu zaniknúť.
    fn finish(
        &self,
        started: BOOL,
        operation: *mut OVERLAPPED,
        process: Option<&Process>,
    ) -> io::Result<usize> {
        let mut gave_up = None;
        if started == 0 {
            match last_code() {
                ERROR_IO_PENDING => gave_up = self.wait(process).err(),
                code => return Err(io::Error::from_raw_os_error(code.cast_signed())),
            }
        }
        if gave_up.is_some() {
            // Ak sa medzitým skončilo, niet čo rušiť; rozhodne až výsledok nižšie.
            // SAFETY: kanál je otvorený a `operation` je začaté volanie, ktoré ešte žije.
            unsafe { CancelIoEx(self.handle.as_raw_handle(), operation) };
        }
        let mut count = 0;
        // SAFETY: ako vyššie; `count` je miesto na výsledok a volanie počká na skutočný koniec.
        let ok =
            unsafe { GetOverlappedResult(self.handle.as_raw_handle(), operation, &mut count, 1) };
        if ok != 0 {
            return Ok(count as usize);
        }
        let error = io::Error::last_os_error();
        Err(gave_up.unwrap_or(error))
    }

    fn wait(&self, process: Option<&Process>) -> io::Result<()> {
        let mut handles = vec![self.done.as_raw_handle()];
        handles.extend(process.map(|process| process.handle.as_raw_handle()));
        let left = self.deadline.saturating_duration_since(Instant::now());
        let left = u32::try_from(left.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: `handles` sú otvorené a ich počet je skutočný.
        match unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, left) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_TIMEOUT => Err(io::Error::new(
                ErrorKind::TimedOut,
                "druhá časť programu neodpovedá",
            )),
            code if code == WAIT_OBJECT_0 + 1 => Err(io::Error::new(
                ErrorKind::ConnectionAborted,
                "druhá časť programu sa skončila skôr, než sa ohlásila",
            )),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut operation = self.operation();
        let operation = &raw mut operation;
        // SAFETY: kanál je otvorený, `length` nie je viac než dĺžka `buffer`, a `buffer` aj
        // `operation` žijú, kým `finish` nepotvrdí koniec.
        let started = unsafe {
            ReadFile(
                self.handle.as_raw_handle(),
                buffer.as_mut_ptr(),
                length,
                ptr::null_mut(),
                operation,
            )
        };
        match self.finish(started, operation, None) {
            // druhá strana spojenie zatvorila
            Err(error) if error.raw_os_error() == Some(ERROR_BROKEN_PIPE.cast_signed()) => Ok(0),
            result => result,
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut operation = self.operation();
        let operation = &raw mut operation;
        // SAFETY: ako pri čítaní; z `buffer` Windows iba číta.
        let started = unsafe {
            WriteFile(
                self.handle.as_raw_handle(),
                buffer.as_ptr(),
                length,
                ptr::null_mut(),
                operation,
            )
        };
        self.finish(started, operation, None)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Kanál, ktorý vytvorilo okno a čaká na skrytú časť.
#[derive(Debug)]
pub struct Server(Pipe);

impl Server {
    /// Vytvorí jedinú inštanciu kanála. Prístup má iba konto, pod ktorým program beží,
    /// Administrators a SYSTEM, a to iba z tohto počítača. Ak taký kanál už niekto vytvoril, zlyhá.
    pub fn create(key: &str) -> Result<Self, SystemError> {
        Self::new(key, PIPE_REJECT_REMOTE_CLIENTS)
    }

    pub(crate) fn new(key: &str, remote: NAMED_PIPE_MODE) -> Result<Self, SystemError> {
        let account = account_sid()?;
        let descriptor = Descriptor::new(&format!(
            "D:P(A;;{CLIENT_ACCESS:#x};;;{account})(A;;{CLIENT_ACCESS:#x};;;BA)(A;;{CLIENT_ACCESS:#x};;;SY)"
        ))?;
        let attributes = descriptor.attributes();
        let name = name(key)?;
        // SAFETY: `name` je ukončený nulou, `attributes` aj `descriptor` volanie prežijú.
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | remote,
                1,
                BUFFER,
                BUFFER,
                0,
                &attributes,
            )
        };
        let handle = own(handle).map_err(error)?;
        Pipe::new(handle, Duration::ZERO).map(Self)
    }

    /// Počká, kým sa pripojí `client`. Každého iného odpojí a čaká ďalej.
    pub fn accept(mut self, client: &Process, time: Duration) -> io::Result<Pipe> {
        self.0.set_limit(time);
        loop {
            if self.connected(client)? {
                return Ok(self.0);
            }
            // Kto by sa pripájal bez prestávky, na limite by sa čakanie nikdy nezastavilo.
            if Instant::now() >= self.0.deadline {
                return Err(ErrorKind::TimedOut.into());
            }
            // SAFETY: kanál je otvorený a je to jeho strana servera.
            unsafe { DisconnectNamedPipe(self.0.handle.as_raw_handle()) };
        }
    }

    /// Počká na jedno pripojenie a povie, či je to `client`.
    fn connected(&self, client: &Process) -> io::Result<bool> {
        let handle = self.0.handle.as_raw_handle();
        let mut operation = self.0.operation();
        let operation = &raw mut operation;
        // SAFETY: kanál je otvorený a `operation` žije, kým `finish` nepotvrdí koniec.
        let started = unsafe { ConnectNamedPipe(handle, operation) };
        match self.0.finish(started, operation, Some(client)) {
            Ok(_) => {}
            Err(error) => match error.raw_os_error().map(i32::cast_unsigned) {
                // pripojil sa skôr, než sa naňho začalo čakať
                Some(ERROR_PIPE_CONNECTED) => {}
                // pripojil sa a hneď odišiel
                Some(ERROR_NO_DATA) => return Ok(false),
                _ => return Err(error),
            },
        }
        let mut id = 0;
        // SAFETY: kanál je otvorený a `id` je miesto na výsledok.
        let known = unsafe { GetNamedPipeClientProcessId(handle, &mut id) };
        Ok(known != 0 && id == client.id)
    }
}

/// Pripojí skrytú časť k oknu a overí, že na druhej strane je proces, ktorý ju spustil. Druhá
/// strana smie zistiť, kto sa pripojil, ale nesmie konať v jeho mene.
pub fn connect(key: &str, time: Duration) -> Result<Pipe, SystemError> {
    let pipe = open(key, time, SECURITY_IDENTIFICATION)?;
    let mut server = 0;
    // SAFETY: kanál je otvorený a `server` je miesto na výsledok.
    check_bool(unsafe { GetNamedPipeServerProcessId(pipe.handle.as_raw_handle(), &mut server) })?;
    if server != parent()? {
        return Err(SystemError::Other(
            "kanál nevytvoril proces, ktorý túto časť spustil".to_owned(),
        ));
    }
    Ok(pipe)
}

/// Pripojí sa bez overenia druhej strany; `level` určuje, čo tá smie robiť v mene pripojeného.
pub(crate) fn open(key: &str, time: Duration, level: u32) -> Result<Pipe, SystemError> {
    let name = name(key)?;
    let end = Instant::now() + time;
    loop {
        // SAFETY: `name` je ukončený nulou; nulové ukazovatele znamenajú predvolené zabezpečenie
        // a žiadny vzorový súbor.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                CLIENT_ACCESS,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | level,
                ptr::null_mut(),
            )
        };
        match own(handle) {
            Ok(handle) => return Pipe::new(handle, time),
            // Práve sa pripojil niekto iný; okno ho hneď odpojí.
            Err(ERROR_PIPE_BUSY) if Instant::now() < end => sleep(Duration::from_millis(20)),
            Err(code) => return Err(error(code)),
        }
    }
}
