//! Príprava programov v okne, bez práv správcu: čo netreba, sa vynechá, ostatné sa nájde v priečinku
//! vedľa programu alebo stiahne a overí. Kým nie je pripravené všetko, Windows sa na povolenie nepýta.
//!
//! Overenie tu iba ušetrí zbytočnú otázku. Rozhodne až skrytá časť, tá si obsah overí sama.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zora_core::programs::{Day, Presence, Program};

use crate::programs::Inventory;
use crate::protocol::ProgramReport;

/// Priečinok vedľa programu, v ktorom sa inštalátory hľadajú najprv.
pub const BESIDE: &str = "Zora-programy";

/// Priečinok na stiahnuté súbory v priečinku ZORY v konte. Po práci sa zmaže.
const DOWNLOADS: &str = "programy";

/// Koľko miesta má ostať voľné okrem samotných súborov: inštalátor sa rozbaľuje a program zaberie
/// viac než on.
const RESERVE: u64 = 2 << 30;

/// Čo okno potrebuje od Windows a zo siete.
pub trait Source {
    /// Stiahne súbor programu, najviac jeho presnú dĺžku. `progress` dostáva počet prijatých bajtov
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
    /// Súbor v priečinku vedľa programu je iný, než má byť; stiahne sa.
    WrongFile,
    /// Sťahuje sa, hotových je toľkoto percent.
    Percent(u32),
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

impl<'a> Shop<'a> {
    /// Prečo sa program inštalovať nemá; `None`, keď sa má.
    pub fn judge(&self, program: &Program) -> Option<ProgramReport> {
        let found = match self.inventory.find(&program.installed) {
            Ok(found) => found,
            Err(reason) => return Some(ProgramReport::Failed(reason)),
        };
        let age = program.age(self.today);
        if program.presence(found.as_ref()) != Presence::Missing {
            Some(ProgramReport::Present(
                found.and_then(|found| found.version),
            ))
        } else if age.refuses() {
            Some(ProgramReport::Skipped(age.to_string()))
        } else {
            None
        }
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
        let mut ready = Vec::new();
        for program in chosen {
            if let Some(report) = self.judge(program) {
                note(program, Step::Done(report));
                continue;
            }
            let name = program.file_name();
            let beside = beside.map(|folder| folder.join(BESIDE).join(&name));
            let nearby = beside.and_then(|path| self.verified(program, &path).transpose());
            let content = match nearby {
                Some(Ok(file)) => Ok(file),
                nearby => {
                    if nearby.is_some() {
                        note(program, Step::WrongFile);
                    }
                    self.fetch(program, &downloads.0, &name, stop, note)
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
    fn verified(&self, program: &Program, path: &Path) -> Result<Option<File>, String> {
        let mut file = match self.source.hold(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            result => result.map_err(|error| error.to_string())?,
        };
        let mut check = || -> io::Result<bool> {
            let right = file.metadata()?.len() == program.size
                && self.source.sha256(&mut file)? == program.sha256;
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
        folder: &Path,
        name: &str,
        stop: &AtomicBool,
        note: &mut dyn FnMut(&Program, Step),
    ) -> Result<File, ProgramReport> {
        let stopped = || ProgramReport::Skipped("sťahovanie si zrušil".to_owned());
        let failed = ProgramReport::Failed;
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        let path = folder.join(name);
        let mut file = fs::create_dir_all(folder)
            .and_then(|()| File::create(&path))
            .map_err(|error| failed(format!("súbor sa nemá kam stiahnuť: {error}")))?;
        let needed = 3 * program.size + RESERVE;
        if self
            .source
            .free_space(folder)
            .is_some_and(|free| free < needed)
        {
            let reason = format!(
                "na disku je málo miesta, treba aspoň {} GB",
                needed.div_ceil(1 << 30)
            );
            return Err(failed(reason));
        }
        let mut shown = None;
        let mut progress = |received: u64| {
            let percent = u32::try_from(received * 100 / program.size).unwrap_or(100);
            if shown != Some(percent) {
                shown = Some(percent);
                note(program, Step::Percent(percent));
            }
            !stop.load(Ordering::Relaxed)
        };
        progress(0);
        let done = self.source.download(program, &mut file, &mut progress);
        drop(file);
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        done.map_err(|reason| failed(format!("súbor sa nepodarilo stiahnuť: {reason}")))?;
        let verified = self.verified(program, &path);
        let verified = verified.map_err(|reason| failed(format!("stiahnutý {reason}")))?;
        verified.ok_or_else(|| failed("stiahnutý súbor zmizol".to_owned()))
    }
}
