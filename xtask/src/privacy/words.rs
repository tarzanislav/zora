//! Súkromný zoznam zakázaných slov: mená, názvy a adresy, ktoré sa nesmú dostať na verejnosť.
//!
//! Zoznam nie je v repozitári a jeho slová sa nesmú objaviť ani vo výpise, lebo výpis z GitHubu
//! je verejný. Hlási sa preto iba poradové číslo riadka v zozname.

use std::fs;
use std::path::Path;

/// Kratšie slovo by sa našlo takmer všade.
const MIN_LENGTH: usize = 3;

/// Načítané slová s číslom riadka v zozname.
#[derive(Default)]
pub struct Words(Vec<(usize, String)>);

impl Words {
    /// Prečíta zoznam: jedno slovo alebo slovné spojenie na riadok, `#` začína poznámku.
    pub fn read(path: &Path) -> Result<Self, String> {
        // cesta sa nevypisuje, sama môže prezrádzať meno
        let text = fs::read_to_string(path)
            .map_err(|e| format!("súkromný zoznam slov sa nedá prečítať: {}", e.kind()))?;
        Self::parse(&text)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut words = Vec::new();
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let word = line.trim();
            if word.is_empty() || word.starts_with('#') {
                continue;
            }
            if word.chars().count() < MIN_LENGTH {
                return Err(format!(
                    "súkromný zoznam slov: riadok {} je kratší ako {MIN_LENGTH} znaky",
                    index + 1
                ));
            }
            words.push((index + 1, fold(word)));
        }
        if words.is_empty() {
            return Err("súkromný zoznam slov je prázdny".to_owned());
        }
        Ok(Self(words))
    }

    /// Počet slov.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Čísla riadkov zoznamu, ktorých slovo sa v texte nachádza – aj ako časť dlhšieho slova,
    /// aby sa našli aj skloňované tvary.
    pub fn found_in(&self, text: &str) -> Vec<usize> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let text = fold(text);
        self.0
            .iter()
            .filter(|(_, word)| text.contains(word.as_str()))
            .map(|(line, _)| *line)
            .collect()
    }
}

/// Zjednotí veľkosť písmen a odstráni diakritiku, takže „Žltohrad“ nájde aj `ZLTOHRAD`.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        // diakritika zapísaná ako samostatný znak (tak ju ukladá napríklad macOS)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'ä' | 'à' | 'â' => 'a',
            'č' | 'ć' | 'ç' => 'c',
            'ď' => 'd',
            'é' | 'ě' | 'ë' => 'e',
            'í' => 'i',
            'ĺ' | 'ľ' | 'ł' => 'l',
            'ň' | 'ń' => 'n',
            'ó' | 'ô' | 'ö' | 'ő' => 'o',
            'ŕ' | 'ř' => 'r',
            'š' | 'ś' => 's',
            'ť' => 't',
            'ú' | 'ů' | 'ü' | 'ű' => 'u',
            'ý' => 'y',
            'ž' | 'ź' | 'ż' => 'z',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_regardless_of_case_accents_and_ending() {
        let words = Words::parse("# poznámka\n\nVymyslená Osada\nžltohrad\n").unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words.found_in("adresa: VYMYSLENA OSADA 5"), [3]);
        assert_eq!(words.found_in("v Žltohrade aj inde"), [4]);
        assert_eq!(words.found_in("z\u{30c}ltohrad"), [4]);
        assert!(words.found_in("iný text").is_empty());
    }

    #[test]
    fn unusable_lists_are_errors_and_do_not_reveal_words() {
        assert!(Words::parse("# iba poznámka\n").is_err());
        let error = Words::parse("dobré\nxq\n").err().unwrap();
        assert!(error.contains("riadok 2") && !error.contains("xq"));
    }
}
