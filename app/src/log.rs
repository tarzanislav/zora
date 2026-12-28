//! Čitateľný záznam behu pre človeka. Zapisuje sa priebežne, takže ostane aj po páde programu.
//!
//! Nie je v ňom meno konta, názov počítača a pracovnej skupiny ani cesta v sieti: tie môžu prísť
//! v texte chyby, preto každý premenlivý text prejde cez [`Hidden`].

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub use zora_core::hidden::Hidden;
use zora_core::record::replace;
use zora_watch::files::FOLDER;
pub use zora_watch::files::{
    create, create_with, dated, forget_old, hold, is_dated, listed, own_folder, read, safe,
};

/// Začiatok názvu záznamu.
pub const PREFIX: &str = "log";
/// Koľko záznamov behov sa uchová na každom mieste.
pub const KEEP: usize = 50;

/// Názov súboru so záznamom.
pub fn file_name(computer: &str, time: [u16; 6]) -> String {
    dated(PREFIX, computer, time)
}

/// Názov záznamu posledného behu bez otázok, ktorý nič nezmenil. Každý počítač má jeden.
pub fn unchanged_name(computer: &str) -> String {
    format!("{PREFIX}-{}-bez-zmeny", safe(computer))
}

/// Rozpísaný záznam.
#[derive(Debug)]
pub struct Log {
    name: String,
    text: String,
    /// `None`, keď sa do súborov zapisovať nesmie.
    file: Option<Result<(File, PathBuf), String>>,
}

/// Kde záznam je a prečo niekde nie je.
#[derive(Debug, Default)]
pub struct Saved {
    /// Uložené súbory, prvý je v profile konta.
    pub files: Vec<PathBuf>,
    /// Prečo sa niektorý uložiť nedal.
    pub problems: Vec<String>,
}

impl Log {
    /// Začne záznam v priečinku konta. Keď sa to nepodarí, práca pokračuje a skúsi sa to na konci
    /// aspoň vedľa programu. Bez priečinka konta ostane záznam iba v pamäti.
    pub fn start(data: Option<&Path>, name: String) -> Self {
        let file = data.map(|data| create(data, &name).map_err(|error| error.to_string()));
        Self {
            name,
            text: String::new(),
            file,
        }
    }

    /// Pridá riadok a hneď ho zapíše.
    pub fn line(&mut self, line: &str) {
        let line = format!("{}\r\n", line.trim_end());
        self.text.push_str(&line);
        if let Some(Ok((file, _))) = &mut self.file
            && let Err(error) = file.write_all(line.as_bytes())
        {
            self.file = Some(Err(error.to_string()));
        }
    }

    /// Dokončí záznam a uloží jeho kópiu aj vedľa programu, ak sa tam dá zapisovať.
    pub fn finish(self, beside: Option<&Path>) -> Saved {
        let mut saved = Saved::default();
        match self.file {
            None => return saved,
            Some(Ok((_, path))) => saved.files.push(path),
            Some(Err(reason)) => saved.problems.push(format!("v profile konta: {reason}")),
        }
        let Some(folder) = beside else {
            return saved;
        };
        let copy = create(folder, &self.name).and_then(|(mut file, path)| {
            file.write_all(self.text.as_bytes())?;
            Ok(path)
        });
        match copy {
            Ok(path) => saved.files.push(path),
            Err(error) => saved.problems.push(format!("vedľa programu: {error}")),
        }
        saved
    }

    /// Dokončí záznam behu, ktorý nič nezmenil. Nahradí ním záznam predošlého takého behu, aby sa pri
    /// opakovanom spúšťaní nehromadili.
    pub fn finish_unchanged(self, name: &str, data: Option<&Path>, beside: Option<&Path>) {
        let Some(file) = self.file else {
            return;
        };
        for parent in data.into_iter().chain(beside) {
            // Kde sa zapisovať nedá, tam záznam nebude; výsledok povie návratový kód.
            let _ = own_folder(parent, FOLDER).and_then(|(folder, _held)| {
                replace(&folder.join(format!("{name}.txt")), &self.text)
            });
        }
        if let Ok((file, path)) = file {
            drop(file);
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TestFolder;

    #[test]
    fn file_name_is_safe() {
        let name = file_name(r"..\Dielňa:1", [2026, 2, 3, 4, 5, 6]);
        assert_eq!(name, "log----Dielňa-1-2026-02-03-040506");
    }

    #[test]
    fn existing_file_is_never_overwritten() {
        let test = TestFolder::new("zaznam-novy");
        let logs = test.0.join(FOLDER);
        fs::create_dir(&logs).unwrap();
        fs::write(logs.join("a.txt"), "cudzie").unwrap();
        for expected in ["a-2.txt", "a-3.txt"] {
            let mut log = Log::start(Some(&test.0), "a".to_owned());
            log.line("prvý");
            // už počas práce je na disku
            assert_eq!(fs::read_to_string(logs.join(expected)).unwrap(), "prvý\r\n");
            let saved = log.finish(None);
            assert_eq!(saved.files, [logs.join(expected)]);
        }
        assert_eq!(fs::read_to_string(logs.join("a.txt")).unwrap(), "cudzie");
    }

    #[test]
    fn copy_goes_beside_the_program_even_when_the_first_place_fails() {
        let test = TestFolder::new("zaznam-kopia");
        let mut log = Log::start(Some(&test.0.join("nie je")), "a".to_owned());
        log.line("text");
        let saved = log.finish(Some(&test.0));
        assert_eq!(saved.files, [test.0.join(FOLDER).join("a.txt")]);
        assert_eq!(fs::read_to_string(&saved.files[0]).unwrap(), "text\r\n");
        assert_eq!(saved.problems.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn planted_links_are_refused() {
        use std::os::unix::fs::symlink;

        let test = TestFolder::new("zaznam-odkaz");
        let target = test.0.join("ciel");
        fs::create_dir(&target).unwrap();
        symlink(&target, test.0.join(FOLDER)).unwrap();
        assert!(create(&test.0, "a").is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

        let own = test.0.join("moje");
        fs::create_dir_all(own.join(FOLDER)).unwrap();
        symlink(target.join("novy"), own.join(FOLDER).join("a.txt")).unwrap();
        let (_, path) = create(&own, "a").unwrap();
        assert!(path.ends_with("a-2.txt"));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }
}
