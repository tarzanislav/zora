//! Čitateľný záznam behu pre človeka. Zapisuje sa priebežne, takže ostane aj po páde programu.
//!
//! Nie je v ňom meno konta, názov počítača a pracovnej skupiny ani cesta v sieti: tie môžu prísť
//! v texte chyby, preto každý premenlivý text prejde cez [`Hidden`].

use std::cmp::Reverse;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use zora_core::record::replace;

use crate::site;

/// Priečinok so záznamami, v profile konta aj vedľa programu.
const FOLDER: &str = "logy";
/// Začiatok názvu záznamu.
pub const PREFIX: &str = "log";
/// Koľko záznamov behov sa uchová na každom mieste.
pub const KEEP: usize = 50;
/// Koľko záznamov môže vzniknúť v tej istej sekunde.
const ATTEMPTS: u32 = 100;

/// Čo sa do záznamu nesmie dostať a čím sa to nahradí.
#[derive(Debug, Clone, Default)]
pub struct Hidden(Vec<(String, &'static str)>);

impl Hidden {
    /// Dlhšie texty majú prednosť, cesta do profilu sa tak nahradí skôr než meno v nej.
    pub fn new(texts: impl IntoIterator<Item = (String, &'static str)>) -> Self {
        let mut hidden = Self::default();
        for (text, instead) in texts {
            hidden.add(text, instead);
        }
        hidden
    }

    /// Pridá ďalší text. Známy už druhýkrát nepridá, nahradil by aj svoju značku.
    pub fn add(&mut self, text: String, instead: &'static str) {
        let known = |(other, _): &(String, _)| other.to_lowercase() == text.to_lowercase();
        if !text.is_empty() && !self.0.iter().any(known) {
            self.0.push((text, instead));
            self.0.sort_by_key(|(text, _)| Reverse(text.len()));
        }
    }

    /// Text bez mien, bez ciest v sieti a na jednom riadku.
    pub fn clean(&self, text: &str) -> String {
        let mut text = without_network_paths(&text.replace(is_invisible, " "));
        for (secret, instead) in &self.0 {
            text = replace_word(&text, secret, instead);
        }
        without_other_accounts(&text)
    }
}

/// Riadiace znaky, iné konce riadka a značky, ktoré menia smer textu alebo ich nevidno. Zlomyseľný text
/// by nimi vedel napodobniť vlastný riadok alebo rozdeliť meno.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Nahradí celé slovo bez ohľadu na veľkosť písmen. Časť dlhšieho slova necháva: meno „adam“ by
/// inak v slove „adamant“ zvyškom prezradilo samo seba.
fn replace_word(text: &str, word: &str, instead: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let word: Vec<char> = word.chars().collect();
    let same = |a: &char, b: &char| a.to_lowercase().eq(b.to_lowercase());
    let inside = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut result = String::new();
    let mut start = 0;
    while let Some(first) = chars.get(start) {
        let end = start + word.len();
        let found = chars
            .get(start..end)
            .is_some_and(|part| part.iter().zip(&word).all(|(a, b)| same(a, b)));
        let before = start.checked_sub(1).and_then(|index| chars.get(index));
        if found && !inside(before) && !inside(chars.get(end)) {
            result.push_str(instead);
            start = end;
        } else {
            result.push(*first);
            start += 1;
        }
    }
    result
}

/// Cestu v sieti nahradí až po najbližšiu úvodzovku, bodkočiarku alebo dvojbodku s medzerou.
/// Môžu v nej byť medzery, preto radšej zmizne viac než menej. Lomky v adrese stránky cestou nie sú.
fn without_network_paths(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    let mut from = 0;
    while let Some(start) = [r"\\", "//"]
        .iter()
        .filter_map(|pair| rest[from..].find(pair))
        .min()
    {
        let start = from + start;
        let (before, path) = rest.split_at(start);
        if path.starts_with("//") && before.ends_with(':') && !before.ends_with("file:") {
            from = start + 2;
            continue;
        }
        result.push_str(before);
        result.push_str("<cesta v sieti>");
        rest = &path[end_of_path(path)..];
        from = 0;
    }
    result + rest
}

/// Kde sa v texte najneskôr končí cesta, ktorou sa začína.
fn end_of_path(path: &str) -> usize {
    let ends = ["\"", "“", "”", ";", ": "];
    let end = ends.iter().filter_map(|end| path.find(end)).min();
    end.unwrap_or(path.len())
}

/// Priečinok iného konta tiež prezradí meno. Vlastné už medzitým nahradili značky.
fn without_other_accounts(text: &str) -> String {
    const USERS: &str = "users";
    let mut result = String::new();
    let mut rest = text;
    loop {
        // Veľkosť písmen sa mení iba v ASCII, takže miesta v oboch textoch sedia.
        let lower = rest.to_ascii_lowercase();
        let found = [r"\users\", "/users/", r"\users/", r"/users\"].map(|part| lower.find(part));
        let Some(start) = found.into_iter().flatten().min() else {
            return result + rest;
        };
        let (before, name) = rest.split_at(start + USERS.len() + 2);
        let end = name.find(['\\', '/']).unwrap_or(name.len());
        result.push_str(before);
        result.push_str("<konto>");
        rest = &name[end.min(end_of_path(name))..];
    }
}

/// Názov súboru so záznamom.
pub fn file_name(computer: &str, time: [u16; 6]) -> String {
    dated(PREFIX, computer, time)
}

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

/// Názov záznamu posledného behu bez otázok, ktorý nič nezmenil. Každý počítač má jeden.
pub fn unchanged_name(computer: &str) -> String {
    format!("{PREFIX}-{}-bez-zmeny", safe(computer))
}

/// Meno počítača v podobe, v akej je v názvoch súborov.
pub fn safe(computer: &str) -> String {
    let safe = |c: char| if c.is_alphanumeric() { c } else { '-' };
    computer.chars().take(63).map(safe).collect()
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
    let file = site::open_itself(path)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TestFolder;

    #[test]
    fn names_and_network_paths_never_reach_the_log() {
        let hidden = Hidden::new([
            ("Eva".to_owned(), "<konto>"),
            ("Žofia Malá".to_owned(), "<konto>"),
            (
                r"C:\Users\Public\AppData\Local".to_owned(),
                "%LOCALAPPDATA%",
            ),
            ("PC-7".to_owned(), "<počítač>"),
            (String::new(), "<nič>"),
        ]);
        for (text, clean) in [
            (
                r"priečinok c:\users\PUBLIC\appdata\local\Zora: Prístup odmietnutý",
                r"priečinok %LOCALAPPDATA%\Zora: Prístup odmietnutý",
            ),
            (r"eva\x a pc-7.", r"<konto>\x a <počítač>."),
            ("ŽOFIA MALÁ, Evangelium", "<konto>, Evangelium"),
            (
                r"súbor \\server\adresar moje veci: chyba; \\server\adresar",
                "súbor <cesta v sieti>: chyba; <cesta v sieti>",
            ),
            (
                r"„\\server\adresar“ → po 5 min",
                "„<cesta v sieti>“ → po 5 min",
            ),
            ("dva\r\nriadky", "dva  riadky"),
            (
                "dva\u{2028}riadky\u{202e}a E\u{200b}va",
                "dva riadky a E va",
            ),
            (
                r"súbor C:\Kontá\Jana Nová\x.dll a c:/Kontá/jana",
                r"súbor C:\Kontá\<konto>\x.dll a c:/Kontá/<konto>",
            ),
            (
                r#"Os { path: "C:\\Kontá\\Eva\\x" }, kód 5"#,
                r#"Os { path: "C:<cesta v sieti>" }, kód 5"#,
            ),
            (
                "http://tauri.localhost/main.js:7 //server/adresar",
                "http://tauri.localhost/main.js:7 <cesta v sieti>",
            ),
            (
                "file://server/a; file:///C:/x",
                "file:<cesta v sieti>; file:<cesta v sieti>",
            ),
            ("", ""),
        ] {
            // Skutočný názov priečinka by hlásila kontrola súkromia.
            let real = |text: &str| text.replace("Kontá", "Users");
            assert_eq!(hidden.clean(&real(text)), real(clean));
        }
    }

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
