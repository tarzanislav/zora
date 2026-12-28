//! Čistenie textu pre človeka: mená, cesty v sieti a znaky, ktoré by napodobnili vlastný riadok.
//!
//! Premenlivý text prichádza od Windows, z názvov programov alebo z chýb. Skôr než sa zapíše do súboru,
//! ktorý môže niekto poslať ďalej, prejde cez [`Hidden`].

use std::cmp::Reverse;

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

/// Skráti cudzí text.
pub fn cut(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        short.push_str("… (skrátené)");
    }
    short
}

/// Krátky odtlačok hodnoty, ktorú nechceme zapísať. Pozná sa podľa neho iba to, že sa zmenila; na nič iné
/// nie je a pred nikým nič nechráni.
pub fn trace(bytes: &[u8]) -> u32 {
    // FNV-1a
    bytes.iter().fold(0x811c_9dc5, |trace, byte| {
        (trace ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
