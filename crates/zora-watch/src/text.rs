//! Čo sa z cudzieho textu smie zapísať. Názvy procesov, programov, úloh a polia udalostí si vymyslel
//! niekto iný: môže v nich byť meno, adresa, príkaz aj pokus napodobniť riadok Dohľadu.

use std::net::IpAddr;

use zora_core::hidden::{Hidden, cut};

/// Najdlhší názov a najdlhší iný text, v znakoch.
const MAX_NAME: usize = 120;
const MAX_TEXT: usize = 300;

/// Čo ostane namiesto vynechaného.
const ADDRESS: &str = "<adresa>";
const ACCOUNT: &str = "<konto>";
const PARAMETERS: &str = "<parametre>";
const SECRET: &str = "<skryté>";

/// Čistí texty podľa mien, ktoré na tomto počítači poznáme.
#[derive(Debug, Clone, Default)]
pub struct Cleaner(Hidden);

impl Cleaner {
    /// `hidden` pozná mená konta a počítača.
    pub fn new(hidden: Hidden) -> Self {
        Self(hidden)
    }

    /// Názov procesu, programu, služby alebo úlohy.
    pub fn name(&self, text: &str) -> String {
        self.clean(text, MAX_NAME)
    }

    /// Iný text, napríklad pole udalosti. Z príkazu ostane iba program.
    pub fn text(&self, text: &str) -> String {
        self.clean(&without_parameters(&cut(text, 4 * MAX_TEXT)), MAX_TEXT)
    }

    /// Cesta v registri alebo k úlohe. Názvy kľúčov, pod ktorými má Windows zóny pre stránky, sú adresy.
    pub fn path(&self, text: &str) -> String {
        const ZONES: &str = "zonemap";
        let zones = text.to_ascii_lowercase().find(ZONES);
        match zones {
            Some(start) => {
                let known = &text[..start + ZONES.len()];
                format!(r"{}\{ADDRESS}", self.clean(known, MAX_TEXT))
            }
            None => self.clean(text, MAX_TEXT),
        }
    }

    fn clean(&self, text: &str, max: usize) -> String {
        // Skracuje sa až po čistení, inak by z mena ostal nespoznaný kus.
        let text = self.0.clean(&cut(text, 4 * max));
        cut(masked(&text).trim(), max)
    }
}

/// Vynechá, čo nasleduje za programom v príkaze.
fn without_parameters(text: &str) -> String {
    // Veľkosť písmen sa mení iba v ASCII, takže miesta v oboch textoch sedia.
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(".exe") {
        let end = from + found + ".exe".len();
        let rest = &text[end..];
        let after = rest.strip_prefix(['"', '“', '”']).unwrap_or(rest);
        let next = after.trim_start();
        let start = text[..end]
            .rfind(['"', '„', '\n'])
            .map_or(0, |index| index + 1);
        let has_path = text[start..end].contains(":\\") || rest.len() > after.len();
        let is_parameter = next.starts_with(['-', '/', '"', '{', '@']);
        if after.len() > next.len() && !next.is_empty() && (is_parameter || has_path) {
            return format!(
                "{} {PARAMETERS}",
                text[..text.len() - next.len()].trim_end()
            );
        }
        from = end;
    }
    text.to_owned()
}

/// Nahradí adresy, označenia kont a hodnoty, ktoré vyzerajú ako heslo.
fn masked(text: &str) -> String {
    let edge = |c: char| c.is_whitespace() || "\"'„“”()[]{},;|".contains(c);
    let mut result = String::new();
    let mut before = "";
    for piece in text.split_inclusive(edge) {
        let word = piece.trim_end_matches(edge);
        match instead(word, before) {
            Some(instead) => {
                result.push_str(instead);
                result.push_str(&piece[word.len()..]);
            }
            None => result.push_str(piece),
        }
        if !word.is_empty() {
            before = word;
        }
    }
    result
}

/// Čím sa má slovo nahradiť; `before` je slovo pred ním.
fn instead(word: &str, before: &str) -> Option<&'static str> {
    let word = word.trim_end_matches(['.', ':']);
    let lower = word.to_lowercase();
    if lower.contains("://") || lower.starts_with("www.") {
        return Some(ADDRESS);
    }
    // Označenie konta človeka; kontá Windows (S-1-5-18) nikoho neprezradia.
    if lower.starts_with("s-1-5-21-") || lower.starts_with("s-1-12-1-") {
        return Some(ACCOUNT);
    }
    if let Some((name, host)) = word.split_once('@')
        && !name.is_empty()
        && !host.is_empty()
    {
        return Some(ADDRESS);
    }
    let secret = [
        "heslo", "password", "passwd", "pwd", "token", "secret", "apikey",
    ];
    if let Some((name, value)) = lower.split_once(['=', ':'])
        && !value.is_empty()
        && secret.iter().any(|word| name.ends_with(word))
    {
        return Some(SECRET);
    }
    let label = before.to_lowercase();
    let label = label.strip_suffix([':', '=']);
    if label.is_some_and(|label| secret.iter().any(|word| label.ends_with(word))) {
        return Some(SECRET);
    }
    // Štvorica čísel môže byť aj verzia, to však povie slovo pred ňou.
    let host = word.rsplit_once(':').map_or(word, |(host, port)| {
        if port.parse::<u16>().is_ok() && host.matches(':').count() == 0 {
            host
        } else {
            word
        }
    });
    let version = ["verzi", "version", "v."]
        .iter()
        .any(|v| before.to_lowercase().starts_with(v));
    let host = host.split_once('%').map_or(host, |(host, _)| host);
    if !version && word.contains(['.', ':']) && host.parse::<IpAddr>().is_ok() {
        return Some(ADDRESS);
    }
    let pairs: Vec<&str> = word.split(['-', ':']).collect();
    let is_pair = |pair: &&str| pair.len() == 2 && pair.bytes().all(|b| b.is_ascii_hexdigit());
    (pairs.len() == 6 && pairs.iter().all(is_pair)).then_some(ADDRESS)
}
