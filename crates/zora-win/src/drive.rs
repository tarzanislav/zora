//! Sieťový adresár ako disk: pripojenie, odpojenie a údaje v Správcovi poverení.
//!
//! Pripája sa výslovne cez sieť Microsoft Windows (SMB). Keby si poskytovateľa vyberal Windows sám,
//! mohol by to skúsiť aj cez HTTP a heslo by odišlo tam. Heslo drží iba [`Connector`] a iba dovtedy,
//! kým ho neodovzdá Windows. Texty chýb neobsahujú server, cestu ani meno.

use std::fs;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ACCOUNT_DISABLED, ERROR_ACCOUNT_EXPIRED, ERROR_ACCOUNT_LOCKED_OUT,
    ERROR_ACCOUNT_RESTRICTION, ERROR_ALREADY_ASSIGNED, ERROR_BAD_DEVICE, ERROR_BAD_NET_NAME,
    ERROR_BAD_NETPATH, ERROR_CONNECTION_REFUSED, ERROR_CONNECTION_UNAVAIL, ERROR_DEV_NOT_EXIST,
    ERROR_DEVICE_ALREADY_REMEMBERED, ERROR_DEVICE_IN_USE, ERROR_FILE_NOT_FOUND,
    ERROR_HOST_UNREACHABLE, ERROR_INVALID_LOGON_HOURS, ERROR_INVALID_NAME, ERROR_INVALID_PASSWORD,
    ERROR_LOGON_FAILURE, ERROR_LOGON_TYPE_NOT_GRANTED, ERROR_MORE_DATA, ERROR_NETNAME_DELETED,
    ERROR_NETWORK_ACCESS_DENIED, ERROR_NETWORK_UNREACHABLE, ERROR_NO_NET_OR_BAD_PATH,
    ERROR_NO_NETWORK, ERROR_NO_SUCH_LOGON_SESSION, ERROR_NOT_CONNECTED, ERROR_NOT_FOUND,
    ERROR_OPEN_FILES, ERROR_PASSWORD_EXPIRED, ERROR_PASSWORD_MUST_CHANGE, ERROR_PATH_NOT_FOUND,
    ERROR_REM_NOT_LIST, ERROR_SEM_TIMEOUT, ERROR_SESSION_CREDENTIAL_CONFLICT,
    ERROR_SMB_GUEST_LOGON_BLOCKED, ERROR_SMB1_NOT_AVAILABLE, ERROR_SUCCESS, FILETIME,
    STATUS_INVALID_SIGNATURE, WIN32_ERROR,
};
use windows_sys::Win32::NetworkManagement::WNet::{
    CONNECT_TEMPORARY, CONNECT_UPDATE_PROFILE, NET_CONNECT_FLAGS, NETRESOURCEW, RESOURCETYPE_DISK,
    WNetAddConnection2W, WNetCancelConnection2W, WNetGetConnectionW, WNetGetProviderNameW,
};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST, CRED_PERSIST_LOCAL_MACHINE, CRED_PERSIST_NONE, CRED_TYPE_DOMAIN_PASSWORD,
    CRED_TYPE_MAXIMUM, CREDENTIALW, CredDeleteW, CredFree, CredGetSessionTypes, CredReadW,
    CredWriteW,
};
use windows_sys::Win32::Security::{
    ImpersonateLoggedOnUser, LOGON32_LOGON_NEW_CREDENTIALS, LOGON32_PROVIDER_WINNT50, LogonUserW,
};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
use windows_sys::Win32::Storage::InstallableFileSystems::WNNC_NET_SMB;
use windows_sys::core::w;
use zora_core::catalog::{Hive, RegistryData};
use zora_core::drive::{Connection, Drive, Letter, Login, Server, SharePath, User};
use zora_core::names::Name;
use zora_core::secret::Secret;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

use crate::error::{check_bool, error, last_code, wide};
use crate::names::UNIX_EPOCH_TICKS;
use crate::security::copy_text;
use crate::{ThisComputer, registry};

/// Poznámka pri údajoch, ktoré uložila ZORA; za ňou je čas zápisu v stovkách nanosekúnd.
const MARK: &str = "ZORA ";
/// O koľko sa čas v poznámke môže líšiť od času, ktorý zapísal Windows (10 s). Väčší rozdiel
/// znamená, že údaje medzitým niekto zmenil a poznámka pri nich iba ostala.
const TOLERANCE: u64 = 100_000_000;

/// Tento počítač, ktorý vie pripojiť jeden disk zadaným heslom.
pub struct Connector {
    drive: Drive,
    password: Option<Secret>,
}

impl Connector {
    /// Heslo sa použije najviac raz a hneď potom sa prepíše.
    pub fn new(drive: Drive, password: Secret) -> Self {
        let password = Some(password);
        Self { drive, password }
    }
}

impl System for Connector {
    fn windows(&self) -> Result<Windows, SystemError> {
        ThisComputer.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        ThisComputer.read(place)
    }

    fn time_zone_name(&self, id: &str) -> Option<String> {
        ThisComputer.time_zone_name(id)
    }

    fn active_name(&self) -> Option<Name> {
        ThisComputer.active_name()
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        match (place, state) {
            (Place::NetworkLogin(server), State::NetworkLogin(Some(login)))
                if *server == self.drive.path.server()
                    && self.drive.user.as_ref() == Some(&login.user) =>
            {
                let password = self.password.take().ok_or(SystemError::UnexpectedType)?;
                sign_in(&self.drive.path, &login.user, &password)
            }
            _ => ThisComputer.write(place, state),
        }
    }

    fn forget_password(&mut self) {
        self.password = None;
    }
}

/// Prečo sa pripojiť alebo odpojiť nedalo, slovami a s radou. Ochrany Windows sa nikdy neobchádzajú,
/// preto rada pri nich vždy smeruje na server.
fn explain(code: WIN32_ERROR) -> SystemError {
    const UNSIGNED: WIN32_ERROR = STATUS_INVALID_SIGNATURE.cast_unsigned();
    let text = match code {
        ERROR_LOGON_FAILURE | ERROR_INVALID_PASSWORD => "server neprijal meno alebo heslo",
        ERROR_ACCESS_DENIED | ERROR_NETWORK_ACCESS_DENIED => {
            "konto nemá k adresáru prístup, povoliť ho treba na serveri"
        }
        ERROR_ACCOUNT_RESTRICTION | ERROR_LOGON_TYPE_NOT_GRANTED => {
            "server toto konto cez sieť nepustí, spravidla preto, že nemá heslo; nastav mu ho na \
             serveri"
        }
        ERROR_PASSWORD_EXPIRED | ERROR_PASSWORD_MUST_CHANGE => {
            "heslo konta už neplatí, treba ho zmeniť na serveri"
        }
        ERROR_ACCOUNT_DISABLED
        | ERROR_ACCOUNT_LOCKED_OUT
        | ERROR_ACCOUNT_EXPIRED
        | ERROR_INVALID_LOGON_HOURS => "konto je na serveri vypnuté alebo zablokované",
        ERROR_BAD_NETPATH
        | ERROR_REM_NOT_LIST
        | ERROR_NO_NET_OR_BAD_PATH
        | ERROR_SEM_TIMEOUT
        | ERROR_NETNAME_DELETED
        | ERROR_CONNECTION_REFUSED
        | ERROR_HOST_UNREACHABLE => {
            "server sa nenašiel alebo neodpovedá; skontroluj jeho názov, či je zapnutý a či je \
             v tej istej sieti"
        }
        ERROR_NO_NETWORK | ERROR_NETWORK_UNREACHABLE => "počítač nie je pripojený k sieti",
        ERROR_BAD_NET_NAME | ERROR_DEV_NOT_EXIST | ERROR_PATH_NOT_FOUND | ERROR_FILE_NOT_FOUND
        | ERROR_INVALID_NAME => "na serveri taký adresár nie je",
        ERROR_SESSION_CREDENTIAL_CONFLICT => {
            "k serveru už je pripojenie pod iným menom alebo s iným heslom; skontroluj ich, prípadne \
             sa odhlás z Windows, prihlás sa a skús to znova"
        }
        ERROR_SMB_GUEST_LOGON_BLOCKED => {
            "server chce pustiť hosťa bez overenia a to Windows odmieta; na serveri vypni prístup \
             pre hostí a vytvor konto"
        }
        UNSIGNED => {
            "server nepodpisuje spojenie a to Windows vyžaduje; zapni na ňom podpisovanie SMB alebo \
             ho aktualizuj"
        }
        ERROR_SMB1_NOT_AVAILABLE => {
            "server vie iba zastaraný protokol SMB1; zapni na ňom SMB2 alebo ho aktualizuj"
        }
        ERROR_ALREADY_ASSIGNED | ERROR_DEVICE_ALREADY_REMEMBERED | ERROR_BAD_DEVICE => {
            "písmeno medzitým obsadil iný disk"
        }
        ERROR_OPEN_FILES | ERROR_DEVICE_IN_USE => {
            "sú na ňom otvorené súbory alebo priečinky; zavri ich a skús to znova"
        }
        ERROR_NO_SUCH_LOGON_SESSION => {
            "pamätať si heslá zakazuje nastavenie tohto počítača, určil ho jeho správca"
        }
        _ => return error(code),
    };
    SystemError::Other(text.to_owned())
}

/// Výsledok funkcie siete, ktorá vracia priamo kód chyby.
fn check(code: WIN32_ERROR) -> Result<(), SystemError> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(explain(code))
    }
}

/// Názov poskytovateľa siete SMB, ako ho pozná tento počítač.
fn provider() -> Result<[u16; 64], SystemError> {
    let mut name = [0; 64];
    let mut size = name.len() as u32;
    // SAFETY: `name` je miesto na výsledok a `size` jeho skutočná dĺžka.
    check(unsafe { WNetGetProviderNameW(WNNC_NET_SMB, name.as_mut_ptr(), &mut size) })?;
    Ok(name)
}

/// Vykoná prácu v novom sieťovom prihlásení, ktoré nemá so spojeniami človeka nič spoločné: Windows
/// v ňom nájde iba tie, ktoré si vytvorí samo. Na tomto počítači ostáva programom to isté konto.
fn in_new_logon(work: impl FnOnce() -> Result<(), SystemError> + Send) -> Result<(), SystemError> {
    let mut token = ptr::null_mut();
    // Meno a heslo Windows pri tomto druhu neoveruje. Použil by ich, iba keby pripojenie nemalo
    // vlastné, a tieto nikde neplatia.
    // SAFETY: texty sú stále a ukončené nulou, `token` je miesto na výsledok.
    check_bool(unsafe {
        LogonUserW(
            w!("zora"),
            w!("."),
            w!(""),
            LOGON32_LOGON_NEW_CREDENTIALS,
            LOGON32_PROVIDER_WINNT50,
            &mut token,
        )
    })?;
    // SAFETY: token je práve otvorený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // Prihlásenie platí iba pre vlákno, ktoré ho prijme, a zanikne s ním.
    thread::scope(|scope| {
        let work = || {
            // SAFETY: token je otvorený a volanie prežije.
            check_bool(unsafe { ImpersonateLoggedOnUser(token.as_raw_handle()) })?;
            work()
        };
        let thread = thread::Builder::new().spawn_scoped(scope, work);
        let thread = thread.map_err(|error| SystemError::Other(error.to_string()))?;
        let interrupted = |_| Err(SystemError::Other("overenie hesla sa prerušilo".to_owned()));
        thread.join().unwrap_or_else(interrupted)
    })
}

/// Pripojí adresár, s písmenom alebo bez neho. Bez `login` použije údaje, ktoré Windows už má.
pub(crate) fn connect(
    letter: Option<Letter>,
    path: &str,
    login: Option<(&User, &Secret)>,
    flags: NET_CONNECT_FLAGS,
) -> Result<(), SystemError> {
    let local = letter.map(|letter| wide(&letter.to_string())).transpose()?;
    let user = login.map(|(user, _)| wide(&user.to_string())).transpose()?;
    let (remote, provider) = (wide(path)?, provider()?);
    let text = |text: Option<&Vec<u16>>| text.map_or(ptr::null(), |text| text.as_ptr());
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpLocalName: text(local.as_ref()).cast_mut(),
        lpRemoteName: remote.as_ptr().cast_mut(),
        lpProvider: provider.as_ptr().cast_mut(),
        ..Default::default()
    };
    // Prázdny text je konto bez hesla, nulový ukazovateľ údaje, ktoré Windows už má.
    let password = login.map_or(ptr::null(), |(_, password)| password.units().as_ptr());
    // SAFETY: všetky texty sú ukončené nulou alebo nulové, volanie ich iba číta a prežijú ho.
    check(unsafe { WNetAddConnection2W(&resource, password, text(user.as_ref()), flags) })
}

/// Zruší pripojenie. Kým sú na ňom otvorené súbory, Windows to odmietne; násilím sa neruší nič.
pub(crate) fn cancel(name: &str, flags: NET_CONNECT_FLAGS) -> Result<(), SystemError> {
    let name = wide(name)?;
    // SAFETY: `name` je text ukončený nulou a volanie prežije.
    check(unsafe { WNetCancelConnection2W(name.as_ptr(), flags, 0) })
}

/// Overí, že sa priečinok dá naozaj otvoriť.
fn open(folder: &Path) -> Result<(), SystemError> {
    let code = |error: io::Error| error.raw_os_error().map(i32::cast_unsigned);
    match fs::read_dir(folder).map_err(code) {
        Ok(_) => Ok(()),
        Err(code) => Err(code.map_or(SystemError::Denied, explain)),
    }
}

/// Pripojí sa k adresáru zadanými údajmi, zatiaľ bez písmena. Iba keď sa dá otvoriť, údaje zapamätá.
/// Overovacie pripojenia zruší vždy.
fn sign_in(path: &SharePath, user: &User, password: &Secret) -> Result<(), SystemError> {
    // Bez písmena sa pripája iba celý zdieľaný adresár.
    let parts: Vec<&str> = path.parts().take(2).collect();
    let share = format!(r"\\{}", parts.join(r"\"));
    let connect = || connect(None, &share, Some((user, password)), CONNECT_TEMPORARY);
    // Toto ukáže, či spojeniam človeka neprekáža iné meno. Heslo však overiť nemusí: keď už k serveru
    // vedie spojenie pod tým istým menom, Windows použije to. Rozhodne až nové prihlásenie.
    connect()?;
    let checked = in_new_logon(|| {
        connect()?;
        let opened = open(Path::new(&path.to_string()));
        let _ = cancel(&share, 0);
        opened
    });
    let server = path.server();
    let done = checked.and_then(|()| {
        // Na server sa mohlo čakať dlho; čo medzitým pribudlo, to sa neprepíše.
        if login(&server)?.is_some() {
            let reason = "Windows medzitým k serveru zapamätal iné údaje";
            return Err(SystemError::Other(reason.to_owned()));
        }
        remember(&server, user, password)
    });
    // Aj keby sa zrušiť nedalo, po odhlásení zanikne samo.
    let _ = cancel(&share, 0);
    done
}

/// Ako dlho si má Windows údaje pamätať: tak dlho, ako vie, teda rovnako ako jeho vlastné nástroje.
///
/// Kratšie trvanie má vo Windows iný súbor. Keby potom človek heslo zmenil v Prieskumníkovi, staré
/// od ZORY by v tom súbore ostalo a po ďalšom prihlásení by sa vrátilo.
fn persistence() -> Result<CRED_PERSIST, SystemError> {
    let mut longest = [CRED_PERSIST_NONE; CRED_TYPE_MAXIMUM as usize];
    // SAFETY: `longest` je miesto na toľko výsledkov, koľko hovorí prvý parameter.
    check_bool(unsafe { CredGetSessionTypes(CRED_TYPE_MAXIMUM, longest.as_mut_ptr()) })?;
    let longest = longest.get(CRED_TYPE_DOMAIN_PASSWORD as usize).copied();
    // Menej znamená, že pamätať si heslá zakazuje nastavenie počítača.
    let longest = longest.filter(|longest| *longest >= CRED_PERSIST_LOCAL_MACHINE);
    longest.ok_or_else(|| explain(ERROR_NO_SUCH_LOGON_SESSION))
}

/// Zapíše údaje do Správcu poverení prihláseného konta.
fn remember(server: &Server, user: &User, password: &Secret) -> Result<(), SystemError> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| (now.as_nanos() / 100) as u64);
    let (target, user) = (wide(server.as_ref())?, wide(&user.to_string())?);
    let comment = wide(&format!("{MARK}{}", now + UNIX_EPOCH_TICKS))?;
    // Ukončovacia nula sa do údajov nepočíta.
    let secret = password
        .units()
        .split_last()
        .map_or(&[][..], |(_, text)| text);
    let credential = CREDENTIALW {
        Type: CRED_TYPE_DOMAIN_PASSWORD,
        TargetName: target.as_ptr().cast_mut(),
        Comment: comment.as_ptr().cast_mut(),
        CredentialBlobSize: size_of_val(secret) as u32,
        CredentialBlob: secret.as_ptr().cast::<u8>().cast_mut(),
        Persist: persistence()?,
        UserName: user.as_ptr().cast_mut(),
        ..Default::default()
    };
    // SAFETY: texty sú ukončené nulou, dĺžka hesla je presná, volanie všetko iba číta a prežije to.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(explain(last_code()));
    }
    Ok(())
}

/// Údaje, ktoré prečítal Windows; uvoľnia sa samy.
struct Found(*mut CREDENTIALW);

impl Drop for Found {
    fn drop(&mut self) {
        // SAFETY: údaje pridelil CredReadW práve na uvoľnenie cez CredFree a uvoľňujú sa raz.
        unsafe { CredFree(self.0.cast()) };
    }
}

/// Zapamätané údaje k serveru. Heslo pri nich Windows nevracia.
fn login(server: &Server) -> Result<Option<Login>, SystemError> {
    let target = wide(server.as_ref())?;
    let mut found = ptr::null_mut();
    // SAFETY: `target` je ukončený nulou, `found` je miesto na výsledok; oboje volanie prežije.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_DOMAIN_PASSWORD, 0, &mut found) } == 0 {
        return match last_code() {
            ERROR_NOT_FOUND => Ok(None),
            code => Err(explain(code)),
        };
    }
    let found = Found(found);
    // SAFETY: po úspechu ukazuje na údaje, ktoré vyplnil Windows; platia, kým žije `found`.
    let credential = unsafe { &*found.0 };
    let text = |text: *const u16| {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: nenulový text v údajoch od Windows je ukončený nulou.
        let text = unsafe { copy_text(text) };
        text.to_string_lossy().into_owned()
    };
    let comment = text(credential.Comment);
    let marked = comment
        .strip_prefix(MARK)
        .and_then(|time| time.parse().ok());
    let FILETIME {
        dwLowDateTime: low,
        dwHighDateTime: high,
    } = credential.LastWritten;
    let written = u64::from(high) << 32 | u64::from(low);
    let user = User::try_from(text(credential.UserName));
    let user = user.map_err(|_| SystemError::Other("ZORA im nerozumie".to_owned()))?;
    Ok(Some(Login {
        user,
        by_zora: marked.is_some_and(|time: u64| time.abs_diff(written) <= TOLERANCE),
    }))
}

pub(crate) fn read_login(server: &Server) -> Result<Reading, SystemError> {
    Ok(Reading::Found(State::NetworkLogin(login(server)?)))
}

/// Zmaže údaje k serveru, ale iba tie, ktoré uložila ZORA a nikto ich odvtedy nezmenil.
pub(crate) fn forget(server: &Server) -> Result<(), SystemError> {
    if !login(server)?.is_some_and(|login| login.by_zora) {
        return Err(SystemError::Other("neuložila ich ZORA".to_owned()));
    }
    let target = wide(server.as_ref())?;
    // SAFETY: `target` je ukončený nulou a volanie prežije.
    check_bool(unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_DOMAIN_PASSWORD, 0) })
}

/// Čo je pod písmenom. Miestny disk aj sieť, ktorú ZORA nepozná, sú chyba: také písmeno sa použiť
/// nedá. Na sieť sa pritom nečaká.
pub(crate) fn read_drive(letter: Letter) -> Result<Reading, SystemError> {
    let key = format!(r"Network\{}", char::from(letter));
    let remembered = match registry::read(Hive::CurrentUser, &key, "RemotePath")? {
        Some(RegistryData::String(path)) => Some(path),
        Some(_) => return Err(SystemError::UnexpectedType),
        None => None,
    };
    let known = |path: String| {
        let path = SharePath::try_from(path);
        path.map_err(|_| SystemError::Other("je pod ním iná sieť".to_owned()))
    };
    let remembered = remembered.map(known).transpose()?;
    let connected = connected(letter)?.map(known).transpose()?;
    let connection = match (connected, remembered) {
        (Some(path), remembered) => Some(Connection {
            remembered: remembered.as_ref() == Some(&path),
            path,
        }),
        // Zapamätaný, ale práve odpojený, napríklad keď je server vypnutý.
        (None, Some(path)) => Some(Connection {
            path,
            remembered: true,
        }),
        (None, None) if is_local(letter) => {
            return Err(SystemError::Other("používa ho iný disk".to_owned()));
        }
        (None, None) => None,
    };
    Ok(Reading::Found(State::NetworkDrive(connection)))
}

fn is_local(letter: Letter) -> bool {
    // SAFETY: funkcia nemá parametre, vráti po jednom bite za každé písmeno od A.
    let drives = unsafe { GetLogicalDrives() };
    drives & (1 << (char::from(letter) as u32 - 'A' as u32)) != 0
}

/// Kam vedie pripojený sieťový disk.
fn connected(letter: Letter) -> Result<Option<String>, SystemError> {
    let local = wide(&letter.to_string())?;
    let mut path = [0; 1024];
    let mut size = path.len() as u32;
    // SAFETY: `local` je ukončený nulou, `path` je miesto na výsledok a `size` jeho skutočná dĺžka.
    let code = unsafe { WNetGetConnectionW(local.as_ptr(), path.as_mut_ptr(), &mut size) };
    match code {
        ERROR_SUCCESS => {
            let end = path.iter().position(|unit| *unit == 0);
            let path = path.get(..end.unwrap_or_default()).unwrap_or_default();
            Ok(Some(String::from_utf16_lossy(path)))
        }
        ERROR_NOT_CONNECTED | ERROR_CONNECTION_UNAVAIL | ERROR_NO_NETWORK => Ok(None),
        ERROR_MORE_DATA => Err(SystemError::UnexpectedType),
        _ => Err(explain(code)),
    }
}

/// Pripojí disk natrvalo údajmi, ktoré Windows už má, teda presne tak, ako to po prihlásení urobí
/// on sám. Keď sa adresár otvoriť nedá, disk neostane.
pub(crate) fn add(letter: Letter, path: &SharePath) -> Result<(), SystemError> {
    connect(
        Some(letter),
        &path.to_string(),
        None,
        CONNECT_UPDATE_PROFILE,
    )?;
    open(Path::new(&format!(r"{letter}\"))).inspect_err(|_| {
        let _ = remove(letter);
    })
}

/// Odpojí disk aj z pamäti konta.
///
/// Naraz sa to robiť nesmie: pri otvorených súboroch by Windows disk nechal pripojený, ale z pamäti
/// konta by ho už zmazal, ukázali to skúšky na zostave 26200. Prvý krok preto pamäť nemení.
pub(crate) fn remove(letter: Letter) -> Result<(), SystemError> {
    let name = letter.to_string();
    if connected(letter)?.is_some() {
        cancel(&name, 0)?;
    }
    let forgotten = cancel(&name, CONNECT_UPDATE_PROFILE);
    // Disk pripojený iba do odhlásenia v pamäti konta nie je a tu už niet čo rušiť.
    match read_drive(letter)? {
        Reading::Found(State::NetworkDrive(None)) => Ok(()),
        _ => forgotten,
    }
}
