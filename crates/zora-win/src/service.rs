//! Služby: spôsob spúšťania, zastavenie a spustenie.

use std::ptr;
use std::slice;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_DEPENDENT_SERVICES_RUNNING, ERROR_MORE_DATA, ERROR_SERVICE_ALREADY_RUNNING,
    ERROR_SERVICE_CANNOT_ACCEPT_CTRL, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE,
    ERROR_SUCCESS,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    ENUM_SERVICE_STATE, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfig2W, QueryServiceConfigW,
    QueryServiceStatus, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG,
    SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_START_PENDING, SERVICE_STATE_ALL, SERVICE_STATUS,
    SERVICE_STATUS_CURRENT_STATE, SERVICE_STOP, SERVICE_STOP_PENDING, SERVICE_STOPPED,
    SERVICE_WIN32, StartServiceW,
};
use zora_core::catalog::{Hive, RegistryData, ServiceStart};
use zora_core::state::{ServiceState, State};
use zora_core::system::{Reading, SystemError};

use crate::error::{check_bool, error, last_code, wide};
use crate::registry;
use crate::security::copy_text;

/// Najdlhšie čakanie na zastavenie alebo spustenie.
const PATIENCE: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(100);

/// Kde má Windows nastavenia služieb.
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";
/// `SERVICE_USERSERVICE_INSTANCE`: kópia služby pre jedno prihlásenie.
const ACCOUNT_SERVICE: u32 = 0x80;

pub(crate) fn read(name: &str) -> Result<Reading, SystemError> {
    let access = SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS;
    let Some(service) = Handle::service(name, access)? else {
        return Ok(Reading::Absent(missing(name)));
    };
    Ok(Reading::Found(State::Service(ServiceState {
        start: service.start_kind()?,
        // Služba, ktorá sa práve zastavuje, sa počíta ako zastavená, pozastavená ako bežiaca.
        running: Some(!matches!(
            service.current()?,
            SERVICE_STOPPED | SERVICE_STOP_PENDING
        )),
    })))
}

/// Spôsob spúšťania sa mení prvý: zakázanú službu medzitým nič nespustí a povolenú sa dá spustiť.
pub(crate) fn write(name: &str, state: &ServiceState) -> Result<(), SystemError> {
    let access = SERVICE_CHANGE_CONFIG
        | match state.running {
            None => 0,
            Some(true) => SERVICE_START | SERVICE_QUERY_STATUS,
            Some(false) => SERVICE_STOP | SERVICE_QUERY_STATUS,
        };
    let service =
        Handle::service(name, access)?.ok_or_else(|| SystemError::Other(missing(name)))?;
    service.set_start_kind(state.start)?;
    match state.running {
        None => Ok(()),
        Some(true) => service.start(),
        Some(false) => service.stop(),
    }
}

/// Koľko služieb práve beží, bez ovládačov.
pub(crate) fn running() -> Result<u32, SystemError> {
    let mut total = 0;
    each(SERVICE_ACTIVE, |part| total += part.len() as u32)?;
    Ok(total)
}

/// Prejde služby v tomto stave, bez ovládačov. Texty v nich platia iba počas volania `visit`.
fn each(
    state: ENUM_SERVICE_STATE,
    mut visit: impl FnMut(&[ENUM_SERVICE_STATUS_PROCESSW]),
) -> Result<(), SystemError> {
    let manager = Handle::manager(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?;
    // Zoznam príde naraz alebo po častiach; typ u64 zaručí zarovnanie jeho štruktúr.
    let mut buffer = vec![0_u64; 8 * 1024];
    let mut resume = 0;
    loop {
        let (mut needed, mut returned) = (0, 0);
        // SAFETY: správca je otvorený, `buffer` je zarovnaný a dĺžka v bajtoch je skutočná, ostatné sú
        // miesta na výsledok; nulová skupina znamená všetky služby.
        let done = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                state,
                buffer.as_mut_ptr().cast(),
                size_of_val(&buffer[..]) as u32,
                &mut needed,
                &mut returned,
                &mut resume,
                ptr::null(),
            )
        };
        let code = if done == 0 {
            last_code()
        } else {
            ERROR_SUCCESS
        };
        // SAFETY: na začiatku zarovnaného miesta vyplnil Windows práve toľkoto štruktúr.
        visit(unsafe { slice::from_raw_parts(buffer.as_ptr().cast(), returned as usize) });
        match code {
            ERROR_SUCCESS => return Ok(()),
            ERROR_MORE_DATA if returned > 0 => {}
            code => return Err(error(code)),
        }
    }
}

/// Jedna služba v prehľade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    /// Názov. Službe konta Windows pridá pri každom prihlásení inú príponu, tá v ňom nie je.
    pub name: String,
    /// Či beží.
    pub running: bool,
    /// Spôsob spúšťania; `None`, keď sa zistiť nedá.
    pub start: Option<ServiceStart>,
}

/// Všetky služby. Spôsob spúšťania je z registra: opýtať sa na každú správcu služieb by trvalo dlhšie.
pub fn all() -> Result<Vec<Overview>, SystemError> {
    let mut found = Vec::new();
    each(SERVICE_STATE_ALL, |part| {
        for service in part {
            // SAFETY: názov vyplnil Windows, je ukončený nulou a leží v tom istom mieste ako štruktúra.
            let name = unsafe { copy_text(service.lpServiceName) };
            let status = &service.ServiceStatusProcess;
            let name = name.to_string_lossy().into_owned();
            let own = match name.rsplit_once('_') {
                Some((own, _)) if status.dwServiceType & ACCOUNT_SERVICE != 0 => own.to_owned(),
                _ => name.clone(),
            };
            let running = !matches!(
                status.dwCurrentState,
                SERVICE_STOPPED | SERVICE_STOP_PENDING
            );
            found.push((name, own, running));
        }
    })?;
    let overview = |(name, own, running): (String, String, bool)| Overview {
        name: own,
        running,
        start: start_in_registry(&name),
    };
    Ok(found.into_iter().map(overview).collect())
}

fn start_in_registry(name: &str) -> Option<ServiceStart> {
    let key = format!(r"{SERVICES}\{name}");
    let number = |value| match registry::read(Hive::LocalMachine, &key, value) {
        Ok(Some(RegistryData::Dword(number))) => Some(number),
        _ => None,
    };
    match number("Start")? {
        SERVICE_AUTO_START if number("DelayedAutostart") == Some(1) => {
            Some(ServiceStart::AutomaticDelayed)
        }
        SERVICE_AUTO_START => Some(ServiceStart::Automatic),
        SERVICE_DEMAND_START => Some(ServiceStart::Manual),
        SERVICE_DISABLED => Some(ServiceStart::Disabled),
        _ => None,
    }
}

fn missing(name: &str) -> String {
    format!("služba {name} na tomto počítači nie je")
}

/// Otvorený správca služieb alebo služba; zatvorí sa sám.
struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: hodnota pochádza z `Handle::new`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { CloseServiceHandle(self.0) };
    }
}

impl Handle {
    fn new(handle: SC_HANDLE) -> Result<Self, u32> {
        if handle.is_null() {
            Err(last_code())
        } else {
            Ok(Self(handle))
        }
    }

    /// Otvorí správcu služieb iba s právami `access`.
    fn manager(access: u32) -> Result<Self, SystemError> {
        // SAFETY: nulové ukazovatele znamenajú tento počítač a jeho aktívnu databázu služieb.
        let manager = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), access) };
        Self::new(manager).map_err(error)
    }

    /// Otvorí službu iba s právami `access`; `None`, keď neexistuje.
    fn service(name: &str, access: u32) -> Result<Option<Self>, SystemError> {
        let name = wide(name)?;
        let manager = Self::manager(SC_MANAGER_CONNECT)?;
        // SAFETY: správca je otvorený a `name` je ukončený nulou.
        let service = unsafe { OpenServiceW(manager.0, name.as_ptr(), access) };
        match Self::new(service) {
            Ok(service) => Ok(Some(service)),
            Err(ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
            Err(code) => Err(error(code)),
        }
    }

    fn start_kind(&self) -> Result<ServiceStart, SystemError> {
        // Podľa Microsoftu má údaj najviac 8 KB. Typ u64 zaručí zarovnanie štruktúry.
        let mut buffer = [0_u64; 1024];
        let mut needed = 0;
        let size = size_of_val(&buffer) as u32;
        // SAFETY: služba je otvorená, `buffer` je zarovnaný a `size` je jeho skutočná dĺžka.
        check_bool(unsafe {
            QueryServiceConfigW(self.0, buffer.as_mut_ptr().cast(), size, &mut needed)
        })?;
        // SAFETY: po úspechu je na začiatku zarovnaného `buffer` vyplnená štruktúra. Číta sa z nej
        // iba číslo, žiadny z jej ukazovateľov.
        let kind = unsafe { (*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()).dwStartType };
        match kind {
            SERVICE_AUTO_START if self.is_delayed()? => Ok(ServiceStart::AutomaticDelayed),
            SERVICE_AUTO_START => Ok(ServiceStart::Automatic),
            SERVICE_DEMAND_START => Ok(ServiceStart::Manual),
            SERVICE_DISABLED => Ok(ServiceStart::Disabled),
            // ovládač spúšťaný so systémom
            _ => Err(SystemError::UnexpectedType),
        }
    }

    fn is_delayed(&self) -> Result<bool, SystemError> {
        let mut info = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: 0,
        };
        let mut needed = 0;
        // SAFETY: služba je otvorená, `info` je štruktúra pre túto otázku a dĺžka je jej veľkosť.
        check_bool(unsafe {
            QueryServiceConfig2W(
                self.0,
                SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                &mut needed,
            )
        })?;
        Ok(info.fDelayedAutostart != 0)
    }

    fn set_start_kind(&self, start: ServiceStart) -> Result<(), SystemError> {
        let kind = match start {
            ServiceStart::Automatic | ServiceStart::AutomaticDelayed => SERVICE_AUTO_START,
            ServiceStart::Manual => SERVICE_DEMAND_START,
            ServiceStart::Disabled => SERVICE_DISABLED,
        };
        // SAFETY: služba je otvorená; SERVICE_NO_CHANGE a nulové ukazovatele nechajú ostatné tak.
        check_bool(unsafe {
            ChangeServiceConfigW(
                self.0,
                SERVICE_NO_CHANGE,
                kind,
                SERVICE_NO_CHANGE,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
            )
        })?;
        if kind != SERVICE_AUTO_START {
            return Ok(());
        }
        let info = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: i32::from(start == ServiceStart::AutomaticDelayed),
        };
        // SAFETY: služba je otvorená a `info` je štruktúra pre túto zmenu; volanie prežije.
        check_bool(unsafe {
            ChangeServiceConfig2W(
                self.0,
                SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                (&raw const info).cast(),
            )
        })
    }

    fn current(&self) -> Result<SERVICE_STATUS_CURRENT_STATE, SystemError> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: služba je otvorená a `status` je miesto na výsledok.
        check_bool(unsafe { QueryServiceStatus(self.0, &mut status) })?;
        Ok(status.dwCurrentState)
    }

    fn stop(&self) -> Result<(), SystemError> {
        let deadline = Instant::now() + PATIENCE;
        let mut asked = false;
        while self.current()? != SERVICE_STOPPED {
            if !asked {
                let mut status = SERVICE_STATUS::default();
                // SAFETY: služba je otvorená a `status` je miesto na výsledok.
                let result = unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) };
                let code = if result == 0 {
                    last_code()
                } else {
                    ERROR_SUCCESS
                };
                match code {
                    ERROR_SUCCESS | ERROR_SERVICE_NOT_ACTIVE => asked = true,
                    // Práve sa spúšťa alebo zastavuje; o chvíľu sa to skúsi znova.
                    ERROR_SERVICE_CANNOT_ACCEPT_CTRL => {}
                    ERROR_DEPENDENT_SERVICES_RUNNING => {
                        return Err(SystemError::Other(
                            "službu potrebujú iné spustené služby".to_owned(),
                        ));
                    }
                    code => return Err(error(code)),
                }
            }
            wait(deadline, "služba sa ani po 30 sekundách nezastavila")?;
        }
        Ok(())
    }

    fn start(&self) -> Result<(), SystemError> {
        let deadline = Instant::now() + PATIENCE;
        // SAFETY: služba je otvorená; nula a nulový ukazovateľ znamenajú spustenie bez parametrov.
        if unsafe { StartServiceW(self.0, 0, ptr::null()) } == 0 {
            match last_code() {
                ERROR_SERVICE_ALREADY_RUNNING => {}
                code => return Err(error(code)),
            }
        }
        loop {
            match self.current()? {
                SERVICE_START_PENDING => {
                    wait(deadline, "služba sa ani po 30 sekundách nespustila")?;
                }
                SERVICE_STOPPED | SERVICE_STOP_PENDING => {
                    return Err(SystemError::Other(
                        "služba sa hneď po spustení zastavila".to_owned(),
                    ));
                }
                _ => return Ok(()),
            }
        }
    }
}

fn wait(deadline: Instant, too_long: &str) -> Result<(), SystemError> {
    if Instant::now() >= deadline {
        return Err(SystemError::Other(too_long.to_owned()));
    }
    sleep(PAUSE);
    Ok(())
}
