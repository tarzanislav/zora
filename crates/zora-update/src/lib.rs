//! Zistenie, stiahnutie a overenie novej verzie ZORY. Súbor potom vymení človek.
//!
//! Čomu veriť, rozhodujú `signed` a `release` v jadre: platí iba podpis vlastníka, nie server ani GitHub.
//! Tu sa rozhoduje, kedy sa ZORA smie na internet pripojiť, a čo sa smie dostať na disk. Či práve
//! nepracuje a či nemá práva správcu, stráži okno. Sieť a Windows zastupuje [`World`], takže sa to dá
//! skúšať na každom systéme.

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod memory;
#[cfg(windows)]
pub mod windows;

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use zora_core::programs::Day;
use zora_core::release::{
    Architecture, LIST, Release, ReleaseFile, SIGNATURES, SITE, Version, newer,
};
use zora_core::signed::{Crypto, Keys, MAX_LIST, MAX_SIGNATURES, Refusal};

pub use memory::Memory;

/// Či pokračovať. Keď ZORA začne pracovať, sťahovanie sa zastaví.
pub type GoOn<'a> = &'a dyn Fn() -> bool;

/// Čo treba od siete a od Windows.
pub trait World: Crypto {
    /// Stiahne z adresy vydaní malý súbor, najviac `max` bajtov.
    fn small(&self, path: &str, max: usize, go_on: GoOn<'_>) -> Result<Vec<u8>, String>;

    /// Stiahne z adresy vydaní presne `size` bajtov.
    fn large(&self, path: &str, size: u64, out: &mut File, go_on: GoOn<'_>) -> Result<(), String>;

    /// Založí nový súbor. Kým je otvorený, nikto iný doň nezapíše ani ho nezmaže.
    fn create(&self, path: &Path) -> io::Result<File>;

    /// Otvorí súbor na čítanie. Kým je otvorený, nikto ho nezmení.
    fn hold(&self, path: &Path) -> io::Result<File>;

    /// Premenuje súbor. Existujúci nikdy neprepíše.
    fn rename_new(&self, from: &Path, to: &Path) -> Result<(), String>;
}

/// Čo sa zistilo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Nič nové, alebo sa ani nezisťovalo.
    Nothing,
    /// Vyšla táto verzia.
    New(Version),
    /// Vyšla verzia, ktorú si táto ZORA stiahnuť nevie: jej zoznam má novší formát alebo v ňom nie je
    /// súbor pre tento procesor.
    ByHand,
}

/// Zisťovanie pre jednu bežiacu ZORU.
#[derive(Clone, Copy)]
pub struct Updater<'a> {
    /// Sieť a Windows.
    pub world: &'a dyn World,
    /// Zabudované kľúče. Bez nich sa ZORA nepripojí nikdy.
    pub keys: &'a Keys,
    /// Verzia, ktorá beží.
    pub running: Version,
    /// Procesor, pre ktorý je zostavená.
    pub architecture: Architecture,
    /// Priečinok ZORY v profile konta.
    pub data: &'a Path,
}

impl Updater<'_> {
    /// Po otvorení okna. Pripojí sa najviac raz za deň a iba so zapnutým zisťovaním; inak zopakuje, čo
    /// už vie. Verziu, ktorú si človek odložil, nepripomína.
    pub fn look(&self, today: Day, go_on: GoOn<'_>) -> Result<Answer, String> {
        let memory = Memory::read(self.data);
        if !memory.on || self.keys.as_slice().is_empty() {
            return Ok(Answer::Nothing);
        }
        let answer = if memory.tried == Some(today.0) {
            match memory.seen {
                Some(version) if version > self.running => Answer::New(version),
                _ => Answer::Nothing,
            }
        } else {
            self.ask(today, go_on)?.0
        };
        Ok(match answer {
            Answer::New(version) if memory.skipped == Some(version) => Answer::Nothing,
            answer => answer,
        })
    }

    /// Zistí to hneď, lebo si to človek vypýtal, aj keď je zisťovanie vypnuté.
    pub fn look_now(&self, today: Day, go_on: GoOn<'_>) -> Result<Answer, String> {
        Ok(self.ask(today, go_on)?.0)
    }

    /// Opýta sa servera. Prijatý zoznam vráti, iba keď je v ňom novšia verzia.
    fn ask(&self, today: Day, go_on: GoOn<'_>) -> Result<(Answer, Option<Release>), String> {
        if self.keys.as_slice().is_empty() {
            return Err(Refusal::NoKeys.to_string());
        }
        // Pokus sa zapíše skôr, než sa ZORA pripojí. Keby sa zapísať nedal, pripájala by sa pri každom
        // spustení.
        let memory = Memory::change(self.data, |memory| memory.tried = Some(today.0))?;
        let get = |name: &str, max| {
            let path = format!("latest/download/{name}");
            self.world.small(&path, max, go_on)
        };
        let list = get(LIST, MAX_LIST)?;
        let signatures = get(SIGNATURES, MAX_SIGNATURES)?;
        let accepted = newer(
            self.world,
            self.keys,
            &list,
            &signatures,
            self.running,
            memory.seen,
        );
        let (answer, release) = match accepted {
            Ok(release) if self.file(&release).is_none() => (Answer::ByHand, None),
            Ok(release) => (Answer::New(release.version), Some(release)),
            Err(Refusal::NotNewer) => (Answer::Nothing, None),
            Err(Refusal::UnknownFormat) => (Answer::ByHand, None),
            Err(refusal) => return Err(refusal.to_string()),
        };
        Memory::change(self.data, |memory| {
            memory.checked = Some(today.0);
            memory.seen = memory
                .seen
                .max(release.as_ref().map(|release| release.version));
        })?;
        Ok((answer, release))
    }

    fn file<'r>(&self, release: &'r Release) -> Option<&'r ReleaseFile> {
        let mut files = release.files.iter();
        files.find(|file| file.architecture == self.architecture)
    }

    /// Stiahne novú verziu do prvého z priečinkov, kam sa dá zapisovať, a vráti jej súbor. Zoznam si
    /// pritom vypýta znova, medzitým mohla vyjsť ďalšia. Existujúci súbor nikdy neprepíše a čo sa
    /// neoverilo, to zmaže.
    pub fn fetch(
        &self,
        today: Day,
        folders: &[PathBuf],
        go_on: GoOn<'_>,
    ) -> Result<PathBuf, String> {
        let (_, release) = self.ask(today, go_on)?;
        let release = release.ok_or("Nová verzia už na stránke projektu nie je.")?;
        let file = self
            .file(&release)
            .ok_or("Nová verzia nie je pre tento procesor.")?;
        let name = format!("Zora-{}.exe", release.version);
        for folder in folders {
            let target = folder.join(&name);
            if fs::symlink_metadata(&target).is_ok() {
                return match self.verify(&target, file) {
                    Ok(()) => Ok(target),
                    Err(_) => Err(format!(
                        "Súbor {} už je a nie je to nová ZORA. Presuň ho inam a skús to znova.",
                        target.display()
                    )),
                };
            }
            let part = Part(folder.join(format!("{name}.cast")));
            // Zvyšok po páde. Ten, do ktorého práve píše iné okno, sa zmazať nedá.
            if fs::remove_file(&part.0).is_err() && fs::symlink_metadata(&part.0).is_ok() {
                return Err("Novú verziu práve sťahuje iné okno ZORY.".to_owned());
            }
            let Ok(mut out) = self.world.create(&part.0) else {
                continue;
            };
            let path = format!("download/v{}/{}", release.version, file.name);
            self.world.large(&path, file.size, &mut out, go_on)?;
            out.sync_all().map_err(|error| error.to_string())?;
            drop(out);
            self.verify(&part.0, file)?;
            self.world.rename_new(&part.0, &target)?;
            // Medzi overením a premenovaním súbor chvíľu nikto nedržal.
            return match self.verify(&target, file) {
                Ok(()) => Ok(target),
                Err(reason) => {
                    let _ = fs::remove_file(&target);
                    Err(reason)
                }
            };
        }
        Err(
            "Novú verziu nie je kam uložiť, vedľa programu ani do Stiahnutých sa nedá zapisovať."
                .to_owned(),
        )
    }

    fn verify(&self, path: &Path, file: &ReleaseFile) -> Result<(), String> {
        let content = self.world.hold(path).map_err(|error| error.to_string())?;
        file.check(self.world, content)
            .map_err(|refusal| format!("Stiahnutý súbor sa neoveril a zmazal sa: {refusal}."))
    }
}

/// Rozrobený súbor; zmaže sa sám, ak medzitým nedostal nový názov.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Server a začiatok cesty k vydaniam.
pub fn address() -> Option<(&'static str, &'static str)> {
    let rest = SITE.strip_prefix("https://")?;
    Some(rest.split_at(rest.find('/')?))
}
