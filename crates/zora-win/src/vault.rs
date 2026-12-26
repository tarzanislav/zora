//! Chránený priečinok na inštalátor: vzniká v `Program Files`, kam bežné konto nezapíše, s náhodným
//! názvom a prístupom iba pre SYSTEM a Administrators.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_SHARING_VIOLATION, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE,
    FILE_FLAG_OPEN_REPARSE_POINT,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
use zora_core::programs::{Evidence, Package, Signature};
use zora_core::system::SystemError;

use crate::error::check_bool;
use crate::files::lock_file;
use crate::hash::sha256;
use crate::package::SignedPackage;
use crate::security::{Descriptor, known_folder, random_key, wide_path};

/// Čím sa začína názov chráneného priečinka; za ním je 32 náhodných šestnástkových číslic.
const PREFIX: &str = "Zora-";
const DIGITS: usize = 32;

/// Súbor, ktorý drží práve inštalujúca ZORA. Zmaže ho Windows, aj keď program spadne.
const LOCK: &str = "Zora.lock";

/// Vlastní ho skupina Administrators, práva nededí a majú ich iba správcovia a systém.
const ACCESS: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Ako dlho sa skúša zmazať priečinok, v ktorom niečo ešte kontroluje antivírus.
const PATIENCE: Duration = Duration::from_secs(5);

/// `Program Files`. Od premenných prostredia ani od konta nezávisí.
pub fn program_files() -> Result<PathBuf, SystemError> {
    known_folder(&FOLDERID_ProgramFiles)
}

/// `Program Files` pre 32-bitové programy.
pub fn program_files_32() -> Result<PathBuf, SystemError> {
    known_folder(&FOLDERID_ProgramFilesX86)
}

/// Právo inštalovať; naraz ho má jediná ZORA v počítači.
#[derive(Debug)]
pub struct Turn(#[allow(dead_code)] File);

impl Turn {
    /// Získa právo a uprace priečinky, ktoré ostali po páde. Chyba je aj to, že práve inštaluje iná
    /// ZORA alebo že v niektorom z nich ešte pracuje inštalátor z minula: dva naraz by si prekážali.
    pub fn take() -> Result<Self, SystemError> {
        let root = program_files()?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .access_mode(GENERIC_WRITE | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(root.join(LOCK));
        let lock = match lock {
            Err(error) if is_held(&error) => {
                let reason = "programy práve mení iná ZORA; skús to, keď skončí";
                return Err(SystemError::Other(reason.to_owned()));
            }
            result => result.map_err(other)?,
        };
        for folder in fs::read_dir(&root).map_err(other)?.flatten() {
            let ours = folder.file_name().to_str().is_some_and(is_ours);
            // Odkaz priečinkom nie je, `file_type` ho nesleduje.
            if ours
                && folder.file_type().is_ok_and(|kind| kind.is_dir())
                && remove(&folder.path()).is_err_and(|error| is_held(&error))
            {
                let reason = "inštalátor, ktorý ZORA spustila predtým, ešte neskončil; počkaj naň \
                              alebo reštartuj počítač a skús to znova";
                return Err(SystemError::Other(reason.to_owned()));
            }
        }
        Ok(Self(lock))
    }
}

/// Či je chyba v tom, že súbor alebo priečinok práve drží iný program.
fn is_held(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.cast_signed())
}

fn other(error: io::Error) -> SystemError {
    SystemError::Other(error.to_string())
}

fn is_ours(name: &str) -> bool {
    let random = name.strip_prefix(PREFIX);
    random.is_some_and(|random| {
        random.len() == DIGITS
            && random
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// Zmaže chránený priečinok, chvíľu to skúša. Kým v ňom čokoľvek beží alebo je otvorené, nezmaže nič:
/// inštalátor by prišiel o dočasné súbory uprostred práce.
fn remove(folder: &Path) -> io::Result<()> {
    let end = Instant::now() + PATIENCE;
    loop {
        let done = check_free(folder)
            .and_then(|()| remove_links(folder))
            .and_then(|()| fs::remove_dir_all(folder));
        if done.is_ok() || Instant::now() >= end {
            return done;
        }
        sleep(Duration::from_millis(250));
    }
}

/// Zmaže v priečinku odkazy na iné priečinky; čo je za nimi, ostáva. V novom profile si Windows zakladá
/// `Content.IE5`, ktorý zakazuje čítať každému, a `remove_dir_all` by na ňom skončil.
fn remove_links(folder: &Path) -> io::Result<()> {
    for inside in fs::read_dir(folder)? {
        let inside = inside?;
        let kind = inside.file_type()?;
        if kind.is_symlink_dir() {
            fs::remove_dir(inside.path())?;
        } else if kind.is_dir() {
            remove_links(&inside.path())?;
        }
    }
    Ok(())
}

/// Vráti chybu, keď priečinok alebo niečo v ňom drží iný program. Bežiaci program sa nedá otvoriť na
/// zápis a jeho pracovný priečinok na zmazanie.
pub(crate) fn check_free(path: &Path) -> io::Result<()> {
    let is_folder = fs::symlink_metadata(path)?.is_dir();
    let mut options = OpenOptions::new();
    if is_folder {
        options.access_mode(DELETE);
    } else {
        options.write(true).share_mode(0);
    }
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    if let Err(error) = options.open(path)
        && is_held(&error)
    {
        return Err(error);
    }
    if is_folder {
        for inside in fs::read_dir(path)? {
            check_free(&inside?.path())?;
        }
    }
    Ok(())
}

/// Chránený priečinok s jediným súborom. S hodnotou zanikne aj on, ak sa nepovie [`Vault::keep`].
#[derive(Debug)]
pub struct Vault {
    folder: PathBuf,
    file: Option<PathBuf>,
    /// Najprv na zápis, po dopísaní na čítanie. Druhému programu nedovolí súbor zmeniť nikdy.
    handle: Option<File>,
    /// Či je už dopísaný.
    sealed: bool,
    kept: bool,
}

impl Vault {
    /// Založí nový priečinok. Existujúci nikdy nepoužije.
    pub fn create() -> Result<Self, SystemError> {
        let random = random_key()?;
        let name = format!("{PREFIX}{}", random.get(..DIGITS).unwrap_or_default());
        let folder = program_files()?.join(name);
        let descriptor = Descriptor::new(ACCESS)?;
        let attributes = descriptor.attributes();
        let path = wide_path(folder.as_os_str())?;
        // SAFETY: `path` je ukončená nulou, `attributes` aj `descriptor` volanie prežijú.
        check_bool(unsafe { CreateDirectoryW(path.as_ptr(), &attributes) })?;
        Ok(Self {
            folder,
            file: None,
            handle: None,
            sealed: false,
            kept: false,
        })
    }

    /// Priečinok po sebe nechá: spustený program v ňom ešte pracuje. Uprace ho ďalší beh.
    pub fn keep(&mut self) {
        self.kept = true;
    }

    /// Cesta k priečinku.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Cesta k súboru v ňom.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Založí v priečinku súbor.
    pub fn create_file(&mut self, name: &str) -> io::Result<()> {
        let path = self.folder.join(name);
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true).share_mode(0);
        self.handle = Some(options.open(&path)?);
        self.file = Some(path);
        Ok(())
    }

    /// Pripíše bajty do súboru.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let missing = || io::Error::other("súbor nie je založený");
        self.handle.as_mut().ok_or_else(missing)?.write_all(bytes)
    }

    /// Dopíše súbor a vráti jeho odtlačok. Počíta ho z disku, z toho istého otvoreného súboru, ktorý
    /// potom drží proti zmene až do konca. Medzi zápisom a otvorením ho zmeniť môže iba správca.
    pub fn seal(&mut self) -> io::Result<String> {
        let missing = || io::Error::other("súbor nie je založený");
        // Program, ktorý má niekto otvorený na zápis, Windows nespustí.
        self.handle = None;
        let file = lock_file(self.file.as_ref().ok_or_else(missing)?)?;
        let hash = sha256(&file)?;
        self.handle = Some(file);
        self.sealed = true;
        Ok(hash)
    }
}

impl Vault {
    /// Overovať sa dá, až keď súbor nikto nezmení.
    fn sealed(&self) -> Result<SignedPackage<'_>, String> {
        let both = self.handle.as_ref().zip(self.file.as_deref());
        let both = both.filter(|_| self.sealed);
        both.map(|(file, path)| SignedPackage::new(file, path))
            .ok_or_else(|| "súbor ešte nie je dopísaný".to_owned())
    }
}

impl Evidence for Vault {
    fn size(&self) -> Result<u64, String> {
        self.sealed()?.size()
    }

    fn signature(&self) -> Result<Signature, String> {
        self.sealed()?.signature()
    }

    fn content(&self) -> Result<Box<dyn Read + '_>, String> {
        self.sealed()?.reader()
    }

    fn signature_stream(&self) -> Result<Vec<u8>, String> {
        self.sealed()?.signature_stream()
    }

    fn package(&self) -> Result<Package, String> {
        self.sealed()?.package()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.handle = None;
        if self.kept {
            return;
        }
        // Čo sa nepodarí teraz, uprace ďalší beh.
        let _ = remove(&self.folder);
    }
}
