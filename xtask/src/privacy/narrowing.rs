//! Zužujúce slová: ZORA je všeobecný nástroj pre kohokoľvek, texty ju nemajú viazať na jedno
//! prostredie ani povolanie.
//!
//! Kmene slov sú zložené z častí, aby pravidlo nehlásilo samo seba a slová v repozitári neboli.

use super::words::fold;

/// Čo napísať namiesto nájdeného slova.
pub const MESSAGE: &str = "slovo, ktoré zužuje určenie programu; \
    použi počítač, bežné konto, správca alebo viac počítačov";

/// Kmene bez diakritiky, hľadajú sa aj uprostred slova.
const STEMS: &[[&str; 2]] = &[
    ["sk", "ol"],
    ["zi", "ak"],
    ["stu", "dent"],
    ["uce", "bn"],
    ["vyu", "cov"],
    ["roz", "vrh"],
    ["ve", "yon"],
    ["sch", "ool"],
    ["class", "room"],
    ["tea", "cher"],
    ["pu", "pil"],
];

/// Kmene, ktoré vadia iba na začiatku slova: licencie bývajú zlučiteľné, zásielky doručiteľné
/// a služby bežiace.
const WORD_STARTS: &[[&str; 2]] = &[["uci", "tel"], ["zi", "ac"]];

/// Celé slová. Kmeň by sa našiel aj v triedení zoznamu, ktoré v poriadku je.
const WHOLE_WORDS: &[[&str; 2]] = &[
    ["trie", "da"],
    ["trie", "dy"],
    ["trie", "du"],
    ["trie", "de"],
    ["trie", "dou"],
    ["trie", "dam"],
    ["trie", "dach"],
];

/// Či text obsahuje zužujúce slovo.
pub fn found_in(text: &str) -> bool {
    let text = fold(text);
    STEMS.iter().any(|stem| text.contains(&stem.concat()))
        || text.split(|c: char| !c.is_alphabetic()).any(|word| {
            WHOLE_WORDS.iter().any(|whole| whole.concat() == word)
                || WORD_STARTS
                    .iter()
                    .any(|start| word.starts_with(&start.concat()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_is_found_with_accents_and_endings() {
        for word in STEMS.iter().chain(WORD_STARTS).chain(WHOLE_WORDS) {
            let word = word.concat();
            assert!(found_in(&format!("Pre {}.", word.to_uppercase())), "{word}");
        }
        for parts in [
            ["Šk", "olský počítač"],
            ["pred\u{161}k", "olské"],
            ["ži", "acke kontá"],
            ["štu", "dentovi"],
            ["uči", "teľka"],
            ["PC_UČE", "BŇA_2"],
        ] {
            assert!(found_in(&parts.concat()), "{parts:?}");
        }
    }

    #[test]
    fn ordinary_text_passes() {
        for text in [
            "bežné (obmedzené) konto, správca, viac počítačov",
            "triedenie zoznamu a triediť podľa názvu",
            "určiteľný používateľ si žiada nežiaduci účinok",
            "zlučiteľné licencie a doručiteľná správa",
            "zastaviť bežiacu službu, bežiace programy",
            "SKUPINA, sekundárny disk, skontrolovať, vyskúšať",
        ] {
            assert!(!found_in(text), "{text}");
        }
    }
}
