//! Spoločný zápis do priečinka `logy`: názvy súborov, ochrana pred odkazmi, upratovanie a pomalé miesta.
//!
//! Píše sem záznam behu, denník, správa pre vývojára aj Dohľad, v profile konta a vedľa programu.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, SystemTime};

/// Priečinok so záznamami, v profile konta aj vedľa programu.
pub const FOLDER: &str = "logy";
/// Koľko záznamov môže vzniknúť v tej istej sekunde.
const ATTEMPTS: u32 = 100;

/// Názov súboru v priečinku záznamov: čo to je, ktorý počítač a kedy.
pub fn dated(
    what: &str,
    computer: &str,
    [year, month, day, hour, minute, second]: [u16; 6],
) -> String {
    let computer = safe(computer);
    format!("{what}-{computer}-{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Či je to názov z [`dated`] pre tento počítač. Na kľúči môžu byť aj súbory iných.
pub fn is_dated(name: &str, what: &str, computer: &str) -> bool {
    let rest = name
        .strip_prefix(what)
        .and_then(|rest| rest.strip_prefix('-')?.strip_prefix(&safe(computer)))
        .and_then(|rest| rest.strip_prefix('-')?.strip_suffix(".txt"));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let lengths = rest.map(|rest| {
        let parts = rest.split('-');
        parts
            .map(|part| if digits(part) { part.len() } else { 0 })
            .collect::<Vec<_>>()
    });
    // rok-mesiac-deň-čas a prípadne poradie v tej istej sekunde
    matches!(lengths.as_deref(), Some([4, 2, 2, 6] | [4, 2, 2, 6, 1..=3]))
}

/// Nechá iba `keep` najnovších súborov tohto druhu a počítača. Rozpísaný denník iného okna sa zmazať
/// nedá.
pub fn forget_old(parent: &Path, what: &str, computer: &str, keep: usize) {
    let own = listed(parent, |name| is_dated(name, what, computer));
    for old in own.into_iter().skip(keep) {
        let _ = fs::remove_file(old);
    }
}

/// Meno počítača v podobe, v akej je v názvoch súborov.
pub fn safe(computer: &str) -> String {
    let safe = |c: char| if c.is_alphanumeric() { c } else { '-' };
    computer.chars().take(63).map(safe).collect()
}

/// Kým hodnota žije, priečinok nikto odkazom nenahradí. Mimo Windows je prázdna.
pub type Held = Option<File>;

/// Založí podpriečinok ZORY, ak ešte nie je, a podrží ho. Odkaz inam odmietne.
pub fn own_folder(parent: &Path, name: &str) -> io::Result<(PathBuf, Held)> {
    let folder = parent.join(name);
    match fs::create_dir(&folder) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let held = hold(&folder)?;
    if !fs::symlink_metadata(&folder)?.is_dir() {
        let reason = format!("„{name}“ nie je obyčajný priečinok");
        return Err(io::Error::new(ErrorKind::NotADirectory, reason));
    }
    Ok((folder, held))
}

/// Podrží priečinok, do ktorého sa ide zapisovať.
#[cfg(windows)]
pub fn hold(folder: &Path) -> io::Result<Held> {
    zora_win::files::hold_folder(folder).map(Some)
}

/// Mimo Windows sa podržať nedá.
#[cfg(not(windows))]
pub fn hold(_: &Path) -> io::Result<Held> {
    Ok(None)
}

/// Vytvorí nový súbor v priečinku záznamov. Existujúci nikdy neprepíše ani neotvorí a cez odkaz,
/// ktorý by tam mohol nastražiť niekto iný, nezapíše.
pub fn create(parent: &Path, name: &str) -> io::Result<(File, PathBuf)> {
    create_with(parent, name, File::options().read(true).write(true))
}

/// Ako [`create`], ale určí aj to, čo so súborom smú robiť iní.
pub fn create_with(
    parent: &Path,
    name: &str,
    options: &mut OpenOptions,
) -> io::Result<(File, PathBuf)> {
    let (folder, _held) = own_folder(parent, FOLDER)?;
    for attempt in 1..=ATTEMPTS {
        let path = folder.join(match attempt {
            1 => format!("{name}.txt"),
            _ => format!("{name}-{attempt}.txt"),
        });
        match options.create_new(true).open(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            result => return result.map(|file| (file, path)),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Obyčajné súbory v priečinku záznamov, ktorých názov prejde cez `wanted`, od najnovšieho. Odkazy sa
/// vynechajú a kde sa čítať nedá, tam nie je nič.
pub fn listed(parent: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let folder = parent.join(FOLDER);
    if !fs::symlink_metadata(&folder).is_ok_and(|about| about.is_dir()) {
        return Vec::new();
    }
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, PathBuf)> = files
        .filter(|file| file.file_name().to_str().is_some_and(&wanted))
        .filter_map(|file| {
            // Výpis priečinka ukazuje čas otvoreného súboru s oneskorením.
            let about = fs::symlink_metadata(file.path()).ok()?;
            let time = about.modified().ok()?;
            about.is_file().then(|| (time, file.path()))
        })
        .collect();
    files.sort();
    files.into_iter().rev().map(|(_, path)| path).collect()
}

/// Prečíta obyčajný súbor, najviac `max` bajtov. Neplatné znaky nahradí.
pub fn read(path: &Path, max: usize) -> io::Result<String> {
    let file = open_itself(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "nie je to obyčajný súbor",
        ));
    }
    let mut bytes = Vec::new();
    file.take(max as u64).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Kým je denník otvorený, iný program ho smie iba čítať.
#[cfg(windows)]
pub fn keep_own(options: &mut OpenOptions) -> &mut OpenOptions {
    zora_win::diagnostics::keep_own(options)
}

/// Mimo Windows sa to zakázať nedá.
#[cfg(not(windows))]
pub fn keep_own(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// Otvorí samotný súbor, nie cieľ odkazu.
#[cfg(windows)]
pub fn open_itself(path: &Path) -> io::Result<File> {
    zora_win::diagnostics::open_itself(path)
}

/// Otvorí súbor, odkaz odmietne.
#[cfg(not(windows))]
pub fn open_itself(path: &Path) -> io::Result<File> {
    match fs::symlink_metadata(path)?.is_symlink() {
        true => Err(ErrorKind::InvalidInput.into()),
        false => File::open(path),
    }
}

/// Súbor, do ktorého píše vlastné vlákno. Pomalý kľúč ani sieť tak nikoho nezdržia.
#[derive(Debug)]
pub struct Slow {
    lines: Sender<(String, bool)>,
    done: Receiver<()>,
}

impl Slow {
    /// `open` súbor otvorí, tiež už v tom vlákne. Keď vráti `None`, nič sa písať nebude.
    pub fn start(open: impl FnOnce() -> Option<File> + Send + 'static) -> Self {
        let (lines, received) = channel::<(String, bool)>();
        let (finished, done) = channel();
        thread::spawn(move || {
            if let Some(file) = open() {
                copy(&received, file);
            }
            drop(finished);
        });
        Self { lines, done }
    }

    /// Pošle text na zápis. `vital` má byť na disku, aj keby hneď potom vypadol prúd.
    pub fn send(&self, text: String, vital: bool) {
        // Keď sa písať nedá, vlákno už skončilo.
        let _ = self.lines.send((text, vital));
    }

    /// Dopíše zvyšok a súbor zavrie; čaká na to najviac `patience`.
    pub fn finish(self, patience: Duration) {
        drop(self.lines);
        // Skončí sa zavretím druhej strany, nie správou.
        let _ = self.done.recv_timeout(patience);
    }
}

/// Na disk sa zápis vynúti, až keď nič ďalšie nečaká. USB kľúč to po každom riadku nestíha.
fn copy(received: &Receiver<(String, bool)>, mut file: File) {
    let mut unsaved = false;
    loop {
        let next = match received.try_recv() {
            Err(TryRecvError::Empty) => {
                if std::mem::take(&mut unsaved) && file.sync_data().is_err() {
                    return;
                }
                received.recv().ok()
            }
            next => next.ok(),
        };
        let Some((text, vital)) = next else {
            break;
        };
        if file.write_all(text.as_bytes()).is_err() {
            return;
        }
        unsaved |= vital;
    }
    if unsaved {
        let _ = file.sync_data();
    }
}
