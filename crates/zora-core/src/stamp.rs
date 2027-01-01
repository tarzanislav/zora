//! Pečiatka v programe: verzia, commit, značka vydania, adresa vydaní a kľúče, ktorým verí. V hotovom
//! `Zora.exe` je ako obyčajný text, takže ju pred podpisom prečíta aj nástroj, ktorý program nespúšťa.

use zora_sign::dvojpodpis::SKUSOBNE_KLUCE;

use crate::release::{SITE, Version};
use crate::signed::Keys;

/// Súbor s verejnými kľúčmi. Je jediný a zabuduje sa celý.
const KEYS: &str = include_str!("../../../nastroje/verejne-kluce.txt");

// Tajná časť skúšobných kľúčov je zverejnená. Program, ktorý by im veril, sa nezostaví.
const _: () = assert!(
    !contains(KEYS, SKUSOBNE_KLUCE.p384) && !contains(KEYS, SKUSOBNE_KLUCE.slhdsa),
    "v nastroje/verejne-kluce.txt je verejný skúšobný kľúč"
);

const fn contains(text: &str, part: &str) -> bool {
    let (text, part) = (text.as_bytes(), part.as_bytes());
    let mut start = 0;
    while start + part.len() <= text.len() {
        let mut same = 0;
        while same < part.len() && text[start + same].eq_ignore_ascii_case(&part[same]) {
            same += 1;
        }
        if same == part.len() {
            return true;
        }
        start += 1;
    }
    false
}

/// Commit, z ktorého sa zostavuje. Pozná ho iba zostava na GitHube, inde je prázdny.
const COMMIT: &str = match option_env!("ZORA_COMMIT") {
    Some(commit) => commit,
    None => "",
};

/// Značka, z ktorej je vydanie, napríklad `v1.2.3`. Nastaví ju iba `vydanie.yml`; inde je prázdna
/// a taký program skript vlastníka nepodpíše.
const TAG: &str = match option_env!("ZORA_ZNACKA") {
    Some(tag) => tag,
    None => "",
};

const BEGIN: &str = "ZORA-PECIATKA\n";
const END: &str = "ZORA-PECIATKA-KONIEC\n";

const PARTS: [&str; 12] = [
    BEGIN,
    "verzia: ",
    env!("CARGO_PKG_VERSION"),
    "\ncommit: ",
    COMMIT,
    "\nvydanie: ",
    TAG,
    "\nadresa: ",
    SITE,
    "\n",
    KEYS,
    END,
];

/// Program ju sám nečíta, `used` ju v ňom udrží.
#[used]
static STAMP: [u8; length(&PARTS)] = join(&PARTS);

const fn length(parts: &[&str]) -> usize {
    let (mut index, mut length) = (0, 0);
    while index < parts.len() {
        length += parts[index].len();
        index += 1;
    }
    length
}

const fn join<const N: usize>(parts: &[&str]) -> [u8; N] {
    let mut joined = [0; N];
    let (mut index, mut end) = (0, 0);
    while index < parts.len() {
        let part = parts[index].as_bytes();
        let mut position = 0;
        while position < part.len() {
            joined[end] = part[position];
            position += 1;
            end += 1;
        }
        index += 1;
    }
    joined
}

/// Commit, z ktorého je program zostavený. V zostave mimo GitHubu je prázdny.
pub fn commit() -> &'static str {
    COMMIT
}

/// Či je program zostavený zo značky vydania. Vývojová zostava ju nemá.
pub fn is_release() -> bool {
    !TAG.is_empty()
}

/// Kľúče zabudované v tomto programe.
pub fn embedded_keys() -> Result<Keys, &'static str> {
    Keys::parse(KEYS)
}

/// Pečiatka prečítaná zo súboru programu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    /// Verzia programu.
    pub version: Version,
    /// Commit, 40 číslic; prázdny v zostave mimo GitHubu.
    pub commit: String,
    /// Značka vydania; prázdna vo vývojovej zostave.
    pub tag: String,
    /// Kde program hľadá nové vydania.
    pub site: String,
    /// Obsah súboru s verejnými kľúčmi.
    pub keys: String,
}

impl Stamp {
    /// Nájde pečiatku v obsahu programu. Musí tam byť práve jedna.
    pub fn find(program: &[u8]) -> Result<Self, &'static str> {
        let begin = only(program, BEGIN).ok_or("pečiatka chýba alebo nie je jediná")?;
        let rest = &program[begin + BEGIN.len()..];
        let end = only(rest, END).ok_or("pečiatka nemá koniec")?;
        let text = std::str::from_utf8(&rest[..end]).map_err(|_| "pečiatka nie je text")?;
        let parts = || {
            let (version, rest) = text.strip_prefix("verzia: ")?.split_once('\n')?;
            let (commit, rest) = rest.strip_prefix("commit: ")?.split_once('\n')?;
            let (tag, rest) = rest.strip_prefix("vydanie: ")?.split_once('\n')?;
            let (site, keys) = rest.strip_prefix("adresa: ")?.split_once('\n')?;
            Some(Self {
                version: version.to_owned().try_into().ok()?,
                commit: commit.to_owned(),
                tag: tag.to_owned(),
                site: site.to_owned(),
                keys: keys.to_owned(),
            })
        };
        parts().ok_or("pečiatka má iný tvar")
    }
}

/// Miesto, kde je text, ak je tam práve raz.
fn only(bytes: &[u8], text: &str) -> Option<usize> {
    let windows = bytes.windows(text.len()).enumerate();
    let mut found = windows.filter(|(_, window)| *window == text.as_bytes());
    let (place, _) = found.next()?;
    found.next().is_none().then_some(place)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn this_program_has_a_readable_stamp() {
        let stamp = Stamp::find(&STAMP).unwrap();
        assert_eq!(stamp.version.to_string(), env!("CARGO_PKG_VERSION"));
        assert_eq!(stamp.commit, COMMIT);
        assert_eq!(stamp.tag, TAG);
        assert_eq!(stamp.site, SITE);
        assert_eq!(stamp.keys, KEYS);
        // Kľúč s preklepom má správny tvar, neprijal by však nič.
        for pair in embedded_keys().unwrap().as_slice() {
            pair.check().unwrap();
        }
    }

    #[test]
    fn public_test_key_would_stop_the_build() {
        let file = |p384: &str, slhdsa: &str| {
            format!("# x\nhlavny-p384: {p384}\nhlavny-slhdsa: {slhdsa}\n")
        };
        let (p384, slhdsa) = (SKUSOBNE_KLUCE.p384, SKUSOBNE_KLUCE.slhdsa);
        for (text, part) in [
            (file(p384, ""), p384),
            (file("", slhdsa), slhdsa),
            (file("", &slhdsa.to_uppercase()), slhdsa),
            (p384.to_owned(), p384),
        ] {
            assert!(contains(&text, part), "{text}");
        }
        assert!(!contains(&file(&p384[1..], &slhdsa[1..]), p384));
        assert!(!contains("", slhdsa));
    }

    #[test]
    fn missing_double_or_damaged_stamp_is_an_error() {
        let good = String::from_utf8(STAMP.to_vec()).unwrap();
        for bad in [
            String::new(),
            format!("{good}{good}"),
            good.replace(END, ""),
            good.replace("verzia: ", "verzia "),
            good.replace("\ncommit: ", " "),
            good.replace("\nvydanie: ", " "),
            good.replace("\nadresa: ", " "),
        ] {
            assert!(Stamp::find(bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(Stamp::find(format!("x\0{good}\0y").as_bytes()).is_ok());
    }
}
