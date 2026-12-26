//! Dôkazy o podpísanom balíku MSI: kto ho podpísal a čo o sebe hovorí. O tom, či sa prijme, rozhoduje
//! [`zora_core::programs::Program::verify`].
//!
//! Volá sa aj s právami správcu, preto sa z balíka číta iba málo a až po overení podpisu: Windows Installer
//! ho otvorí ako databázu na čítanie, nič z neho nespustí.

use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Seek};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows::Win32::System::Com::StructuredStorage::{IStorage, STGFMT_DOCFILE, StgOpenStorageEx};
use windows::Win32::System::Com::{
    STATFLAG_NONAME, STATSTG, STGM_READ, STGM_SHARE_DENY_WRITE, STGM_SHARE_EXCLUSIVE,
};
use windows::core::{Interface, PCWSTR};
use windows_sys::Win32::Foundation::{
    CERT_E_CHAINING, CERT_E_REVOKED, CERT_E_UNTRUSTEDROOT, HANDLE, S_OK, TRUST_E_BAD_DIGEST,
    TRUST_E_EXPLICIT_DISTRUST, TRUST_E_NOSIGNATURE, WIN32_ERROR,
};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_COMMON_NAME,
    szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::WinTrust::{
    CRYPT_PROVIDER_SGNR, WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData,
};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MSIDBOPEN_READONLY, MSIHANDLE, MsiCloseHandle, MsiDatabaseOpenViewW, MsiGetSummaryInformationW,
    MsiOpenDatabaseW, MsiRecordGetStringW, MsiSummaryInfoGetPropertyW, MsiViewExecute,
    MsiViewFetch, PID_TEMPLATE,
};
use windows_sys::core::{BOOL, GUID, PCSTR, PWSTR};
use zora_core::programs::{Authority, Evidence, Package, Signature};
use zora_core::system::SystemError;

use crate::error::{check, wide};
use crate::hash::sha256;
use crate::security::wide_path;
use crate::trust::{Subject, verify};

/// Balík MSI. Podpis sa tak overuje ako podpis balíka, aj keby súbor vyzeral aj ako niečo iné.
const MSI: GUID = GUID::from_u128(0x000C10F1_0000_0000_C000_000000000046);

/// Najdlhší text z certifikátu alebo z balíka v znakoch.
const MAX_TEXT: usize = 256;

/// Balík, ktorý je otvorený tak, že ho nikto nezmení.
#[derive(Debug, Clone, Copy)]
pub struct SignedPackage<'a> {
    file: &'a File,
    path: &'a Path,
}

impl<'a> SignedPackage<'a> {
    /// `file` je otvorený súbor na ceste `path`.
    pub fn new(file: &'a File, path: &'a Path) -> Self {
        Self { file, path }
    }

    /// Či certifikáty podpisu niekto odvolal. Windows sa na to opýta na internete a doplní si pritom aj
    /// chýbajúci koreňový certifikát, preto to patrí iba do okna. Keď odpoveď nedostane, je to `false`.
    pub fn is_revoked(&self) -> bool {
        self.ask(true, |result, _| result == CERT_E_REVOKED)
            .unwrap_or(false)
    }

    /// Obsah súboru od začiatku.
    pub(crate) fn reader(self) -> Result<Box<dyn Read + 'a>, String> {
        let mut file = self.file;
        file.rewind().map_err(|error| error.to_string())?;
        Ok(Box::new(file))
    }

    fn ask<T>(&self, online: bool, read: impl FnOnce(i32, HANDLE) -> T) -> Result<T, SystemError> {
        let subject = Subject {
            path: &wide_path(self.path.as_os_str())?,
            file: self.file.as_raw_handle(),
            kind: Some(MSI),
            online,
        };
        Ok(verify(&subject, read))
    }
}

impl Evidence for SignedPackage<'_> {
    fn size(&self) -> Result<u64, String> {
        let about = self.file.metadata();
        Ok(about.map_err(|error| error.to_string())?.len())
    }

    fn signature(&self) -> Result<Signature, String> {
        let answer = self.ask(false, |result, state| {
            match result {
            S_OK => signature(state)
                .ok_or_else(|| "súbor má podpis, ktorého certifikáty nie sú v poriadku".to_owned()),
            TRUST_E_NOSIGNATURE => Err("súbor nie je podpísaný".to_owned()),
            TRUST_E_BAD_DIGEST => Err("súbor niekto po podpísaní zmenil".to_owned()),
            CERT_E_REVOKED | TRUST_E_EXPLICIT_DISTRUST => {
                Err("súbor má podpis, ktorému Windows zakázal veriť".to_owned())
            }
            CERT_E_UNTRUSTEDROOT | CERT_E_CHAINING => Err(
                "súbor má podpis od certifikačnej autority, ktorú tento Windows nepozná; pripoj ho \
                 k internetu a skús to znova"
                    .to_owned(),
            ),
            code => Err(format!("súbor nemá platný podpis (kód {code:#010x})")),
        }
        });
        answer.map_err(|error| error.to_string())?
    }

    fn content(&self) -> Result<Box<dyn Read + '_>, String> {
        self.reader()
    }

    fn signature_stream(&self) -> Result<Vec<u8>, String> {
        signature_stream(self.path)
            .map_err(|error| format!("prúd podpisu balíka sa nedá prečítať: {error}"))
    }

    fn package(&self) -> Result<Package, String> {
        read(self.path).map_err(|error| format!("súbor sa nedá prečítať ako balík MSI: {error}"))
    }
}

/// Najväčší prúd podpisu, aký ZORA prečíta; pravý má rádovo desiatky kilobajtov. Chráni pred neúmernou
/// pamäťou pri podvrhnutom súbore.
const MAX_SIGNATURE: usize = 16 << 20;

/// Chyba volania knižnice `windows`.
fn com(error: windows::core::Error) -> SystemError {
    SystemError::Other(error.message())
}

/// Prečíta prúd `\5DigitalSignature` zloženého súboru cez Structured Storage, iba na čítanie. Tento
/// prúd podpis balíka MSI nekryje, preto sa doň dá dopísať značka bez porušenia podpisu.
fn signature_stream(path: &Path) -> Result<Vec<u8>, SystemError> {
    let file = wide_path(path.as_os_str())?;
    let name = wide("\u{5}DigitalSignature")?;
    let mut raw: *mut c_void = ptr::null_mut();
    // SAFETY: `file` je ukončený nulou, `IStorage::IID` patrí k žiadanému rozhraniu a `raw` je miesto
    // na výsledok; možnosti, zabezpečenie ani vyhradený údaj netreba. DOCFILE otvorí aj súbor s väčšími
    // sektormi; otvára sa iba na čítanie a iné zapisovanie sa nepustí.
    unsafe {
        StgOpenStorageEx(
            PCWSTR(file.as_ptr()),
            STGM_READ | STGM_SHARE_DENY_WRITE,
            STGFMT_DOCFILE,
            0,
            None,
            None,
            &IStorage::IID,
            &mut raw,
        )
    }
    .map_err(com)?;
    // SAFETY: po úspechu `raw` ukazuje na objekt `IStorage`, ktorý táto hodnota prevezme a raz uvoľní.
    let storage = unsafe { IStorage::from_raw(raw) };
    // SAFETY: `name` je ukončený nulou; vyhradené ukazovatele sú nulové a prúd sa otvára iba na čítanie.
    let stream = unsafe {
        storage.OpenStream(
            PCWSTR(name.as_ptr()),
            None,
            STGM_READ | STGM_SHARE_EXCLUSIVE,
            0,
        )
    }
    .map_err(com)?;
    let mut stat = STATSTG::default();
    // SAFETY: `stat` je miesto na výsledok; meno prúdu sa nepýta, preto ho Windows neprideľuje.
    unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }.map_err(com)?;
    let size = usize::try_from(stat.cbSize).unwrap_or(usize::MAX);
    if size > MAX_SIGNATURE {
        return Err(SystemError::Other(
            "prúd podpisu balíka je neúmerne veľký".to_owned(),
        ));
    }
    let mut buffer = vec![0_u8; size];
    let mut done = 0;
    while done < size {
        let mut got = 0_u32;
        let left = (size - done).min(u32::MAX as usize) as u32;
        // SAFETY: zapisuje sa do `buffer` v jeho medziach, `left` je zvyšná dĺžka a `got` miesto na počet.
        unsafe { stream.Read(buffer[done..].as_mut_ptr().cast(), left, Some(&mut got)) }
            .ok()
            .map_err(com)?;
        if got == 0 {
            break;
        }
        done += got as usize;
    }
    buffer.truncate(done);
    Ok(buffer)
}

/// Kto súbor podpísal, z podrobností o práve overenom podpise. `None`, keď niektorý certifikát nie je bez
/// výhrad v poriadku: Windows niektoré chyby na želanie konta prehliadne, napríklad koniec platnosti.
fn signature(state: HANDLE) -> Option<Signature> {
    // SAFETY: `state` vrátilo úspešné overenie a ešte sa neuvoľnilo.
    let data = unsafe { WTHelperProvDataFromStateData(state) };
    if data.is_null() {
        return None;
    }
    let signer = |stamp: BOOL| {
        // SAFETY: `data` patrí k overeniu, ktoré sa ešte neuvoľnilo; pečiatka, ktorá nie je, vráti nulu.
        let signer = unsafe { WTHelperGetProvSignerFromChain(data, 0, stamp, 0) };
        // SAFETY: ukazovateľ je nulový alebo platí do uvoľnenia overenia.
        unsafe { signer.as_ref() }
    };
    let own = Certificates::new(signer(0)?)?;
    let first = own.get(0)?;
    let stamp_issuers = match signer(1) {
        None => Vec::new(),
        Some(stamp) => Certificates::new(stamp)?.issuers()?,
    };
    Some(Signature {
        name: attribute(first, szOID_COMMON_NAME)?,
        organization: attribute(first, szOID_ORGANIZATION_NAME)?,
        issuers: own.issuers()?,
        stamp_issuers,
    })
}

/// Reťaz certifikátov od toho, ktorým je súbor podpísaný, po koreň.
struct Certificates<'a>(&'a CRYPT_PROVIDER_SGNR);

impl<'a> Certificates<'a> {
    fn new(signer: &'a CRYPT_PROVIDER_SGNR) -> Option<Self> {
        // SAFETY: ukazovateľ je nulový alebo platí rovnako dlho ako `signer`.
        let chain = unsafe { signer.pChainContext.as_ref() }?;
        let fine = signer.dwError == 0 && chain.TrustStatus.dwErrorStatus == 0;
        fine.then_some(Self(signer))
    }

    fn get(&self, index: u32) -> Option<&'a CERT_CONTEXT> {
        let signer = ptr::from_ref(self.0).cast_mut();
        // SAFETY: `signer` platí a funkcia z neho iba číta; certifikát, ktorý nie je, vráti nulu.
        let found = unsafe { WTHelperGetProvCertFromChain(signer, index) };
        // SAFETY: ukazovateľ je nulový alebo platí rovnako dlho ako `signer`.
        let found = unsafe { found.as_ref() }?;
        // SAFETY: to isté platí o samotnom certifikáte.
        unsafe { found.pCert.as_ref() }
    }

    /// Všetky certifikačné autority v reťazi. Odtlačok kľúča sa počíta z neho samého: hotové odtlačky si
    /// Windows ukladá k certifikátu a ten môže pochádzať z konta.
    fn issuers(&self) -> Option<Vec<Authority>> {
        (1..self.0.csCertChain)
            .map(|index| {
                let certificate = self.get(index)?;
                // SAFETY: údaje o certifikáte platia rovnako dlho ako on.
                let about = unsafe { certificate.pCertInfo.as_ref() }?;
                let key = &about.SubjectPublicKeyInfo.PublicKey;
                // SAFETY: kľúč patrí certifikátu a má presne uvedenú dĺžku.
                let key = unsafe { std::slice::from_raw_parts(key.pbData, key.cbData as usize) };
                Some(Authority {
                    name: attribute(certificate, szOID_COMMON_NAME).unwrap_or_default(),
                    key: sha256(key).ok()?,
                })
            })
            .collect()
    }
}

/// Jeden údaj o majiteľovi certifikátu.
fn attribute(certificate: &CERT_CONTEXT, what: PCSTR) -> Option<String> {
    let mut text = [0; MAX_TEXT];
    // SAFETY: certifikát platí, `what` je stála značka údaja a `text` má uvedenú dĺžku.
    let length = unsafe {
        CertGetNameStringW(
            certificate,
            CERT_NAME_ATTR_TYPE,
            0,
            what.cast(),
            text.as_mut_ptr(),
            text.len() as u32,
        )
    };
    // Dĺžka je aj s nulou na konci; plné miesto znamená, že sa text skrátil.
    let length = (length as usize).checked_sub(1)?;
    let whole = length > 0 && length + 1 < text.len();
    whole.then(|| String::from_utf16_lossy(&text[..length]))
}

/// Otvorená vec služby Windows Installer; zatvorí sa sama.
struct Handle(MSIHANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: vec otvoril `open`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { MsiCloseHandle(self.0) };
    }
}

/// Otvorí vec funkciou, ktorá ju zapíše na dané miesto.
fn open(with: impl FnOnce(*mut MSIHANDLE) -> WIN32_ERROR) -> Result<Handle, SystemError> {
    let mut handle = 0;
    check(with(&mut handle))?;
    Ok(Handle(handle))
}

/// Prečíta text funkciou, ktorá ho zapíše na dané miesto. Dlhší, než sa čaká, je chyba.
fn text(with: impl FnOnce(PWSTR, *mut u32) -> WIN32_ERROR) -> Result<String, SystemError> {
    let mut text = [0; MAX_TEXT];
    let mut length = text.len() as u32;
    check(with(text.as_mut_ptr(), &mut length))?;
    let text = text.get(..length as usize).unwrap_or_default();
    Ok(String::from_utf16_lossy(text))
}

/// Prečíta z balíka to, podľa čoho sa rozhoduje.
fn read(path: &Path) -> Result<Package, SystemError> {
    let path = wide_path(path.as_os_str())?;
    // SAFETY: cesta je ukončená nulou, druhý údaj je stála značka čítania.
    let package = open(|to| unsafe { MsiOpenDatabaseW(path.as_ptr(), MSIDBOPEN_READONLY, to) })?;
    let property = |name: &str| -> Result<String, SystemError> {
        // Názvy sú iba tie nižšie, z balíka sa do otázky nedostane nič.
        let query = wide(&format!(
            "SELECT `Value` FROM `Property` WHERE `Property` = '{name}'"
        ))?;
        // SAFETY: balík je otvorený a otázka je ukončená nulou.
        let view = open(|to| unsafe { MsiDatabaseOpenViewW(package.0, query.as_ptr(), to) })?;
        // SAFETY: otázka je pripravená a nemá premenné údaje.
        check(unsafe { MsiViewExecute(view.0, 0) })?;
        // SAFETY: otázka je položená; keď taký údaj nie je, vráti chybu.
        let row = open(|to| unsafe { MsiViewFetch(view.0, to) })?;
        // SAFETY: riadok je otvorený a miesto na text má uvedenú dĺžku.
        text(|to, length| unsafe { MsiRecordGetStringW(row.0, 1, to, length) })
    };
    // SAFETY: balík je otvorený, cesta k inému má byť nulová a meniť sa nebude nič.
    let summary = open(|to| unsafe { MsiGetSummaryInformationW(package.0, ptr::null(), 0, to) })?;
    let (mut kind, mut number) = (0, 0);
    // SAFETY: súhrn je otvorený, `kind` a `number` sú miesta na výsledok a miesto na text má uvedenú dĺžku;
    // čas sa nepýta, ten ukazovateľ smie byť nulový.
    let platform = text(|to, length| unsafe {
        MsiSummaryInfoGetPropertyW(
            summary.0,
            PID_TEMPLATE,
            &mut kind,
            &mut number,
            ptr::null_mut(),
            to,
            length,
        )
    })?;
    Ok(Package {
        code: property("ProductCode")?,
        upgrade_code: property("UpgradeCode")?,
        product: property("ProductName")?,
        manufacturer: property("Manufacturer")?,
        version: property("ProductVersion")?,
        platform,
    })
}
