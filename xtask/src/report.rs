//! Výpis chýb: pre človeka ako text, na GitHube ako anotácia viditeľná priamo pri zmene.

/// Jedna nájdená chyba.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Súbor v repozitári, ak sa chyba týka súboru.
    pub file: Option<String>,
    /// Riadok, počítaný od 1.
    pub line: Option<usize>,
    /// Stĺpec, počítaný od 1.
    pub column: Option<usize>,
    /// Opis. Nikdy neobsahuje nájdenú hodnotu, lebo výpis z GitHubu je verejný.
    pub message: String,
}

impl Finding {
    /// Chyba, ktorá sa netýka konkrétneho súboru.
    pub fn general(message: String) -> Self {
        Self {
            file: None,
            line: None,
            column: None,
            message,
        }
    }

    /// Chyba celého súboru.
    pub fn in_file(file: &str, message: String) -> Self {
        Self {
            file: Some(file.to_owned()),
            ..Self::general(message)
        }
    }

    /// Vypíše chybu v podobe vhodnej pre miesto, kde kontrola beží.
    pub fn print(&self) {
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            println!("{}", self.annotation());
        } else {
            println!("CHYBA {}", self.text());
        }
    }

    fn text(&self) -> String {
        let mut place = self.file.clone().unwrap_or_default();
        for number in [self.line, self.column].into_iter().flatten() {
            place.push_str(&format!(":{number}"));
        }
        if place.is_empty() {
            self.message.clone()
        } else {
            format!("{place}: {}", self.message)
        }
    }

    fn annotation(&self) -> String {
        let mut properties = Vec::new();
        if let Some(file) = &self.file {
            properties.push(format!("file={}", escape_property(file)));
        }
        if let Some(line) = self.line {
            properties.push(format!("line={line}"));
        }
        if let Some(column) = self.column {
            properties.push(format!("col={column}"));
        }
        let space = if properties.is_empty() { "" } else { " " };
        format!(
            "::error{space}{}::{}",
            properties.join(","),
            escape(&self.message)
        )
    }
}

/// Vypíše oznámenie, ktoré kontrolu nezastaví.
pub fn notice(message: &str) {
    say("notice", message);
}

/// Vypíše upozornenie. Kontrolu tiež nezastaví, človek si ho však má všimnúť.
pub fn warning(message: &str) {
    say("warning", message);
}

fn say(kind: &str, message: &str) {
    if std::env::var_os("GITHUB_ACTIONS").is_some() {
        println!("::{kind}::{}", escape(message));
    } else {
        println!("{message}");
    }
}

/// Bez tejto úpravy by text z kontrolovaného súboru mohol GitHubu podstrčiť vlastný príkaz.
fn escape(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn escape_property(text: &str) -> String {
    escape(text).replace(':', "%3A").replace(',', "%2C")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotation_is_escaped() {
        let finding = Finding {
            file: Some("a,b:c.txt".to_owned()),
            line: Some(3),
            column: Some(7),
            message: "100 %\n::error::podvrh".to_owned(),
        };
        assert_eq!(
            finding.annotation(),
            "::error file=a%2Cb%3Ac.txt,line=3,col=7::100 %25%0A::error::podvrh"
        );
        assert_eq!(finding.text().lines().next(), Some("a,b:c.txt:3:7: 100 %"));
    }

    #[test]
    fn annotation_without_a_place() {
        assert_eq!(Finding::general("x".to_owned()).annotation(), "::error::x");
    }
}
