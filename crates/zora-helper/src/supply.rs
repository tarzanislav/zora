//! Príprava programov v okne, bez práv správcu: čo netreba, sa vynechá, ostatné sa nájde v priečinku
//! vedľa programu alebo stiahne a overí. Kým nie je pripravené všetko, Windows sa na povolenie nepýta.
//!
//! Overenie tu iba ušetrí zbytočnú otázku. Rozhodne až skrytá časť, tá si obsah overí sama.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zora_core::programs::{Day, Program};

use crate::programs::{Inventory, judge};
use crate::protocol::ProgramReport;

/// Priečinok vedľa programu, v ktorom sa inštalátory hľadajú najprv.
pub const BESIDE: &str = "Zora-programy";

/// Priečinok na stiahnuté súbory v priečinku ZORY v konte. Po práci sa zmaže.
const DOWNLOADS: &str = "programy";

/// Koľko má na disku ostať voľné, aby ho programy nezaplnili celý.
const RESERVE: u64 = 200 << 20;

/// Čo okno potrebuje od Windows a zo siete.
pub trait Source {
    /// Stiahne súbor programu, najviac jeho prípustnú dĺžku. `progress` dostáva počet prijatých bajtov
    /// a vráti, či pokračovať.
    fn download(
        &self,
        program: &Program,
        file: &mut File,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), String>;

    /// Otvorí súbor na čítanie. Kým je otvorený, nikto ho nezmení.
    fn hold(&self, path: &Path) -> io::Result<File>;

    /// Odtlačok otvoreného súboru.
    fn sha256(&self, file: &mut File) -> io::Result<String>;

    /// Overí otvorený súbor podľa pravidiel namiesto odtlačku, pozri [`Program::verify`]. Okno smie na
    /// internet, preto zistí aj to, či vydavateľ svoj certifikát neodvolal.
    fn verify(&self, program: &Program, file: &File, path: &Path) -> Result<Program, String>;

    /// Voľné miesto na disku s týmto priečinkom, ak sa dá zistiť.
    fn free_space(&self, folder: &Path) -> Option<u64>;
}

/// Všetko o programoch, čo okno potrebuje.
#[derive(Clone, Copy)]
pub struct Shop<'a> {
    /// Zabudovaný zoznam.
    pub programs: &'a [Program],
    /// Čo je nainštalované.
    pub inventory: &'a dyn Inventory,
    /// Odkiaľ sa berú súbory.
    pub source: &'a dyn Source,
    /// Dnešný deň.
    pub today: Day,
}

/// Program s overeným obsahom, ktorý už nikto nezmení.
#[derive(Debug)]
pub struct Ready<'a> {
    /// Program zo zoznamu.
    pub program: &'a Program,
    /// Jeho súbor, nastavený na začiatok.
    pub content: File,
}

/// Čo sa pri príprave deje.
#[derive(Debug)]
pub enum Step {
    /// Súbor v priečinku vedľa programu sa nepoužije, toto je dôvod; stiahne sa.
    WrongFile(String),
    /// Sťahuje sa, hotových je toľkoto percent.
    Percent(u32),
    /// Súbor bez pevného odtlačku je overený a má v sebe túto verziu.
    Verified(String),
    /// Program sa inštalovať nebude, toto je výsledok.
    Done(ProgramReport),
}

/// Stiahnuté súbory; po práci zmiznú.
#[derive(Debug)]
pub struct Downloads(PathBuf);

impl Downloads {
    /// Priečinok v priečinku ZORY `data`. Zvyšok po páde sa zmaže.
    pub fn new(data: &Path) -> Self {
        let downloads = Self(data.join(DOWNLOADS));
        downloads.clear();
        downloads
    }

    fn clear(&self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Koľko miesta treba na ďalší program, keď sú tieto pred ním už pripravené.
fn needed_space(program: &Program, ready: &[Ready<'_>]) -> u64 {
    let installed = |program: &Program| u64::from(program.disk) << 20;
    // Stiahnutá a chránená kópia, program a najviac raz toľko dočasne pri rozbaľovaní.
    let own = 2 * (program.size + installed(program));
    // Pripravený súbor na disku už je. Pribudne program a Windows Installer si nechá kópiu balíka.
    let before = ready.iter().map(|ready| ready.program);
    let before: u64 = before.map(|other| other.size + installed(other)).sum();
    own + before + RESERVE
}

impl<'a> Shop<'a> {
    /// Prečo sa program inštalovať nemá; `None`, keď sa má.
    pub fn judge(&self, program: &Program) -> Option<ProgramReport> {
        judge(self.inventory, program, self.today)
    }

    /// Pripraví programy jeden po druhom. Čo sa pripraviť nedá alebo netreba, ohlási; ostatným to
    /// neprekáža. Po `stop` sa už nič nestiahne.
    pub fn prepare(
        &self,
        chosen: &[&'a Program],
        beside: Option<&Path>,
        downloads: &Downloads,
        stop: &AtomicBool,
        note: &mut dyn FnMut(&Program, Step),
    ) -> Vec<Ready<'a>> {
        let mut ready: Vec<Ready<'a>> = Vec::new();
        for program in chosen {
            if let Some(report) = self.judge(program) {
                note(program, Step::Done(report));
                continue;
            }
            let needed = needed_space(program, &ready);
            // Priečinok na stiahnuté súbory ešte byť nemusí, ten nad ním áno.
            let disk = downloads.0.parent().unwrap_or(&downloads.0);
            if self
                .source
                .free_space(disk)
                .is_some_and(|free| free < needed)
            {
                let reason = format!(
                    "na disku je málo miesta, treba aspoň {} MB voľných",
                    needed.div_ceil(1 << 20)
                );
                note(program, Step::Done(ProgramReport::Failed(reason)));
                continue;
            }
            let name = program.file_name();
            let beside = beside.map(|folder| folder.join(BESIDE).join(&name));
            let nearby = beside.and_then(|path| self.verified(program, &path, note).transpose());
            let content = match nearby {
                Some(Ok(file)) => Ok(file),
                nearby => {
                    if let Some(Err(reason)) = nearby {
                        note(program, Step::WrongFile(reason));
                    }
                    self.fetch(program, &downloads.0.join(&name), stop, note)
                }
            };
            match content {
                Ok(content) => ready.push(Ready { program, content }),
                Err(report) => note(program, Step::Done(report)),
            }
        }
        ready
    }

    /// Otvorí súbor a overí ho; `None`, keď tam nie je.
    fn verified(
        &self,
        program: &Program,
        path: &Path,
        note: &mut dyn FnMut(&Program, Step),
    ) -> Result<Option<File>, String> {
        let mut file = match self.source.hold(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            result => result.map_err(|error| error.to_string())?,
        };
        if program.latest.is_some() {
            let exact = self.source.verify(program, &file, path)?;
            file.rewind().map_err(|error| error.to_string())?;
            note(program, Step::Verified(exact.version));
            return Ok(Some(file));
        }
        let mut check = || -> io::Result<bool> {
            let right = file.metadata()?.len() == program.size
                && Some(self.source.sha256(&mut file)?) == program.sha256;
            file.rewind()?;
            Ok(right)
        };
        match check() {
            Ok(true) => Ok(Some(file)),
            Ok(false) => Err(
                "súbor nie je ten, ktorý ZORA pozná; vydavateľ ho možno vymenil, skús \
                              novšiu ZORU"
                    .to_owned(),
            ),
            Err(error) => Err(error.to_string()),
        }
    }

    fn fetch(
        &self,
        program: &Program,
        path: &Path,
        stop: &AtomicBool,
        note: &mut dyn FnMut(&Program, Step),
    ) -> Result<File, ProgramReport> {
        let stopped = || ProgramReport::Skipped("sťahovanie si zrušil".to_owned());
        let failed = ProgramReport::Failed;
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let mut file = fs::create_dir_all(path.parent().unwrap_or(path))
            .and_then(|()| File::create(path))
            .map_err(|error| failed(format!("súbor sa nemá kam stiahnuť: {error}")))?;
        let mut shown = None;
        let mut progress = |received: u64| {
            // Dĺžka súboru bez pevného odtlačku je v zozname iba približná.
            let percent = (received * 100 / program.size).min(100) as u32;
            if shown != Some(percent) {
                shown = Some(percent);
                note(program, Step::Percent(percent));
            }
            !stop.load(Ordering::Relaxed)
        };
        progress(0);
        let done = self.source.download(program, &mut file, &mut progress);
        drop(file);
        if done.is_err() {
            // Nedokončený by ostatným programom iba zaberal miesto.
            let _ = fs::remove_file(path);
        }
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        done.map_err(|reason| failed(format!("súbor sa nepodarilo stiahnuť: {reason}")))?;
        let verified = self.verified(program, path, note);
        let verified = verified.map_err(|reason| failed(format!("stiahnutý {reason}")))?;
        verified.ok_or_else(|| failed("stiahnutý súbor zmizol".to_owned()))
    }
}
