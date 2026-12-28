//! Otázky pre WMI a volanie jeho metódy. Na stav ochrany systému a súčastí Windows iné rozhranie nie je.
//!
//! Každé volanie beží vo vlastnom vlákne. COM v ňom má vlastné nastavenie a okna ZORY sa netýka.

use std::ptr;
use std::thread;

use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_TOO_LATE};
use windows::Win32::Security::PSECURITY_DESCRIPTOR;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoInitializeSecurity, CoSetProxyBlanket, CoUninitialize, EOAC_DISABLE_AAA,
    EOAC_NO_CUSTOM_MARSHAL, EOAC_NONE, EOLE_AUTHENTICATION_CAPABILITIES,
    RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IDENTIFY, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VT_UI4};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WBEM_E_ACCESS_DENIED,
    WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
    WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_S_TIMEDOUT, WbemLocator,
};
use windows::core::{BSTR, Error, IUnknown, PCWSTR, Param};
use zora_core::system::SystemError;

use crate::error::wide;
use crate::security::{Absolute, Descriptor};

/// Najdlhšie čakanie na jeden riadok odpovede, v milisekundách.
const PATIENCE: i32 = 60_000;

/// Kto smie volať späť program, ktorý vytvára bod obnovenia: Windows, jeho služby a správca. Zoznam
/// určuje Microsoft pri `SRSetRestorePointW`.
const CALLERS: &str = "O:BAG:BAD:(A;;0x3;;;SY)(A;;0x3;;;LS)(A;;0x3;;;NS)(A;;0x3;;;BA)(A;;0x3;;;PS)";

fn failure(error: &Error) -> SystemError {
    let code = error.code();
    if [E_ACCESSDENIED.0, WBEM_E_ACCESS_DENIED.0].contains(&code.0) {
        SystemError::Denied
    } else {
        let text = error.message();
        SystemError::Other(
            format!("Windows hlási chybu {:#010x} {text}", code.0)
                .trim_end()
                .to_owned(),
        )
    }
}

pub(crate) fn done<T>(result: windows::core::Result<T>) -> Result<T, SystemError> {
    result.map_err(|error| failure(&error))
}

/// COM v jednom vlákne; skončí s ním.
struct Com;

impl Com {
    fn start() -> Result<Self, SystemError> {
        // SAFETY: vlákno je nové a COM v ňom ešte nikto nezačal.
        done(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok())?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: patrí k úspešnému začiatku v tom istom vlákne a volá sa raz.
        unsafe { CoUninitialize() };
    }
}

/// Vykoná `work` vo vlastnom vlákne, v ktorom je pripravený COM.
pub(crate) fn apart<T: Send>(
    work: impl FnOnce() -> Result<T, SystemError> + Send,
) -> Result<T, SystemError> {
    let done = thread::scope(|scope| {
        let work = || {
            let _com = Com::start()?;
            work()
        };
        scope.spawn(work).join()
    });
    done.unwrap_or_else(|_| {
        Err(SystemError::Other(
            "volanie Windows sa prerušilo".to_owned(),
        ))
    })
}

/// To isté pre prácu, pri ktorej Windows volá program späť.
pub(crate) fn with_callbacks<T: Send>(
    work: impl FnOnce() -> Result<T, SystemError> + Send,
) -> Result<T, SystemError> {
    apart(|| {
        let callers = Absolute::new(&Descriptor::new(CALLERS)?)?;
        // SAFETY: `callers` volanie prežije; ostatné nulové údaje znamenajú predvolené služby.
        let set = unsafe {
            CoInitializeSecurity(
                Some(PSECURITY_DESCRIPTOR(callers.as_ptr())),
                -1,
                None,
                None,
                RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
                RPC_C_IMP_LEVEL_IDENTIFY,
                None,
                EOLE_AUTHENTICATION_CAPABILITIES(EOAC_DISABLE_AAA.0 | EOAC_NO_CUSTOM_MARSHAL.0),
                None,
            )
        };
        match set {
            // V programe už niečo COM používa a platí zabezpečenie, ktoré si nastavilo.
            Err(error) if error.code() != RPC_E_TOO_LATE => Err(failure(&error)),
            _ => work(),
        }
    })
}

/// Volania cez toto rozhranie budú šifrované a v mene tohto programu. Platí to iba preň, na ukazovateľ
/// na iné rozhranie toho istého objektu nie, preto sa neprevádza.
fn secure(proxy: impl Param<IUnknown>) -> Result<(), SystemError> {
    // SAFETY: `proxy` je platný a volanie prežije.
    done(unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    })
}

fn connect(namespace: &str) -> Result<IWbemServices, SystemError> {
    // SAFETY: označenie je stále a COM v tomto vlákne beží.
    let locator: windows::core::Result<IWbemLocator> =
        unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) };
    let locator = done(locator)?;
    let (namespace, none) = (BSTR::from(namespace), BSTR::new());
    let limit = WBEM_FLAG_CONNECT_USE_MAX_WAIT.0;
    // SAFETY: všetky texty volanie prežijú; prázdne znamenajú konto, pod ktorým program beží.
    let services =
        unsafe { locator.ConnectServer(&namespace, &none, &none, &none, limit, &none, None) };
    let services = done(services)?;
    secure(&services)?;
    Ok(services)
}

/// Jeden riadok odpovede.
pub(crate) struct Row(IWbemClassObject);

impl Row {
    fn get(&self, name: &str) -> Option<VARIANT> {
        let name = wide(name).ok()?;
        let mut value = VARIANT::default();
        // SAFETY: `name` je ukončený nulou a `value` je miesto na výsledok.
        let done = unsafe { (self.0).Get(PCWSTR(name.as_ptr()), 0, &mut value, None, None) };
        done.ok().map(|()| value)
    }

    /// Číslo. WMI ho posiela so znamienkom, aj keď ho nemá.
    pub(crate) fn number(&self, name: &str) -> Option<u32> {
        let value = self.get(name)?;
        if ![VT_I4, VT_UI4].contains(&value.vt()) {
            return None;
        }
        // SAFETY: táto časť má druh aj hodnotu a vyplnená je vždy.
        let whole = unsafe { &value.Anonymous.Anonymous };
        // SAFETY: druh hovorí, že je vyplnené štvorbajtové číslo.
        Some(unsafe { whole.Anonymous.ulVal })
    }

    pub(crate) fn text(&self, name: &str) -> Option<String> {
        let value = self.get(name)?;
        if value.vt() != VT_BSTR {
            return None;
        }
        // SAFETY: ako pri čísle.
        let whole = unsafe { &value.Anonymous.Anonymous };
        // SAFETY: druh hovorí, že je vyplnený text; iba sa skopíruje.
        Some(unsafe { &whole.Anonymous.bstrVal }.to_string())
    }
}

/// Opýta sa a z každého riadka odpovede vyberie, čo treba. Riadok, ktorý nemá čakaný tvar, je chyba.
pub(crate) fn query<T: Send>(
    namespace: &str,
    question: &str,
    pick: fn(&Row) -> Option<T>,
) -> Result<Vec<T>, SystemError> {
    apart(|| {
        let services = connect(namespace)?;
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        // SAFETY: texty volanie prežijú.
        let rows =
            unsafe { services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(question), flags, None) };
        let rows: IEnumWbemClassObject = done(rows)?;
        secure(&rows)?;
        let mut found = Vec::new();
        loop {
            let mut row = [None];
            let mut count = 0;
            // SAFETY: `row` je miesto na jeden riadok a `count` na ich počet.
            let code = unsafe { rows.Next(PATIENCE, &mut row, &mut count) };
            done(code.ok())?;
            if code.0 == WBEM_S_TIMEDOUT.0 {
                return Err(SystemError::Other(
                    "Windows ani po minúte neodpovedal".to_owned(),
                ));
            }
            let [Some(row)] = row else {
                return Ok(found);
            };
            found.push(pick(&Row(row)).ok_or(SystemError::UnexpectedType)?);
        }
    })
}

/// Zavolá metódu s jedným textovým údajom a vráti jej kód; nula je úspech.
pub(crate) fn call(
    namespace: &str,
    class: &str,
    method: &str,
    (parameter, value): (&str, &str),
) -> Result<u32, SystemError> {
    apart(|| {
        let services = connect(namespace)?;
        let (class, method) = (BSTR::from(class), BSTR::from(method));
        // BSTR je vždy ukončený nulou.
        let name = PCWSTR(method.as_ptr());
        let mut described = None;
        // SAFETY: `class` volanie prežije a `described` je miesto na výsledok.
        done(unsafe {
            services.GetObject(
                &class,
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                Some(&mut described),
                None,
            )
        })?;
        let described: IWbemClassObject = described.ok_or(SystemError::UnexpectedType)?;
        let mut shape = None;
        // SAFETY: `name` je ukončený nulou, `shape` je miesto na výsledok a tvar odpovede netreba.
        done(unsafe { described.GetMethod(name, 0, &mut shape, ptr::null_mut()) })?;
        let shape = shape.ok_or(SystemError::UnexpectedType)?;
        // SAFETY: volanie nemá podmienky.
        let input = done(unsafe { shape.SpawnInstance(0) })?;
        let parameter = wide(parameter)?;
        let value = VARIANT::from(value);
        // SAFETY: názov údaja je ukončený nulou a hodnota volanie prežije.
        done(unsafe { input.Put(PCWSTR(parameter.as_ptr()), 0, &value, 0) })?;
        let mut answer = None;
        // SAFETY: texty aj `input` volanie prežijú a `answer` je miesto na výsledok.
        done(unsafe {
            services.ExecMethod(
                &class,
                &method,
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &input,
                Some(&mut answer),
                None,
            )
        })?;
        let answer = answer.ok_or(SystemError::UnexpectedType)?;
        (Row(answer).number("ReturnValue")).ok_or(SystemError::UnexpectedType)
    })
}
