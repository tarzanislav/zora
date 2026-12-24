//! Zoznam aplikácií a to, čo v ňom nesmie byť nikdy.

use std::collections::HashSet;

use serde::Deserialize;

use crate::catalog::{Problem, check_text, is_valid_id};
use crate::choice::{self, Choice};

/// Podporovaná verzia formátu.
const FORMAT: u32 = 1;

/// Zoznam zabudovaný do programu: cesta v repozitári a obsah.
pub const EMBEDDED: (&str, &str) = (
    "catalog/aplikacie.json",
    include_str!("../../../../catalog/aplikacie.json"),
);

/// Čím sa začína označenie každej aplikácie.
pub const PREFIX: &str = "aplikacia.";

const MAX_NAME: usize = 40;
const MAX_TEXT: usize = 300;

/// Vydavateľ samotného Windows. Čo podpísal, je súčasť systému.
const SYSTEM: &str = "cw5n1h2txyewy";

/// Časti názvov balíkov, ktoré ZORA neodoberie nikdy, a prečo. Radšej priveľa než primálo.
const PROTECTED: &[(&str, &[&str])] = &[
    (
        "patrí k Obchodu, bez neho by sa aplikácie nemali odkiaľ vrátiť",
        &["Store", "AppInstaller"],
    ),
    ("stráži počítač", &["SecHealth", "Security", "Defender"]),
    ("kreslí stránky aj iným programom", &["Edge", "WebView"]),
    (
        "bez neho sa neotvoria niektoré obrázky a videá",
        &["Extension", "Codec"],
    ),
    (
        "potrebujú ho iné aplikácie",
        &[
            "VCLibs",
            "UI.Xaml",
            "NET.Native",
            "AppRuntime",
            "Compatibility",
            "IdentityProvider",
        ],
    ),
    (
        "patrí k bežnej práci s počítačom",
        &[
            "Photos",
            "Calculator",
            "Notepad",
            "Paint",
            "ScreenSketch",
            "Camera",
            "Terminal",
        ],
    ),
    ("pomáha pri riešení problémov", &["GetHelp", "QuickAssist"]),
    (
        "Windows ho označuje ako neodoberateľný",
        &["ECApp", "Narrator", "AsyncTextService"],
    ),
];

/// Jedna aplikácia, ktorú vie ZORA odobrať.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// Trvalé označenie, napríklad `aplikacia.pocasie`. Ukladá sa do profilov.
    pub id: String,
    /// Rodinné meno balíka: názov, podčiarkovník a skratka vydavateľa. Na verzii nezávisí.
    pub family: String,
    /// Od ktorej úrovne upratovania sa ponúka.
    pub level: Level,
    /// Názov.
    pub name: String,
    /// Čo to je.
    pub description: String,
    /// Čo človek odobratím stratí, aj s údajmi aplikácie v jeho konte.
    pub loses: String,
}

/// Úroveň upratovania.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Hry a aplikácie, bez ktorých sa nič nepokazí; iba pre prihlásené konto.
    Lite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    apps: Vec<App>,
}

/// Prečíta a overí zoznam. Stačí jedna chyba a nevráti sa žiadna aplikácia.
pub fn load(file: &str, text: &str) -> Result<Vec<App>, Vec<Problem>> {
    let problem = |setting: Option<&App>, line, message| Problem {
        file: file.to_owned(),
        setting: setting.map(|app| app.id.clone()),
        line,
        message,
    };
    let list: File = serde_json::from_str(text).map_err(|error| {
        let message = format!("súbor sa nedá prečítať: {error}");
        vec![problem(None, Some(error.line()), message)]
    })?;
    let mut problems = Vec::new();
    if list.format != FORMAT {
        let message = format!("neznáma verzia formátu {}, čakám {FORMAT}", list.format);
        problems.push(problem(None, None, message));
    }
    let mut seen = HashSet::new();
    for app in &list.apps {
        let mut messages = check(app);
        for (what, own) in [
            ("označenie", &app.id),
            ("rodinné meno", &app.family),
            ("názov", &app.name),
        ] {
            if !seen.insert((what, own.to_lowercase())) {
                messages.push(format!("{what} už má iná aplikácia"));
            }
        }
        let own = messages.into_iter();
        problems.extend(own.map(|message| problem(Some(app), None, message)));
    }
    if problems.is_empty() {
        Ok(list.apps)
    } else {
        Err(problems)
    }
}

/// Prečíta zoznam zabudovaný v programe.
pub fn embedded() -> Result<Vec<App>, Vec<Problem>> {
    load(EMBEDDED.0, EMBEDDED.1)
}

/// Oddelí aplikácie od ostatného výberu.
pub fn separate(apps: &[App], choices: Vec<Choice>) -> Result<(Vec<&App>, Vec<Choice>), String> {
    choice::separate(apps, PREFIX, |app| &app.id, choices)
}

fn check(app: &App) -> Vec<String> {
    let mut out = Vec::new();
    if !(app.id.starts_with(PREFIX) && is_valid_id(&app.id)) {
        out.push("označenie má mať tvar aplikacia.nazov".to_owned());
    }
    if !is_family(&app.family) {
        out.push("rodinné meno balíka nemá správny tvar".to_owned());
    }
    if let Some(why) = protection(&app.family) {
        out.push(format!("balík sa odoberať nesmie: {why}"));
    }
    for (what, text, max) in [
        ("názov", &app.name, MAX_NAME),
        ("popis", &app.description, MAX_TEXT),
        ("čo človek stratí", &app.loses, MAX_TEXT),
    ] {
        check_text(what, text, max, &mut out);
    }
    out
}

/// Prečo sa balík odobrať nesmie; `None`, keď smie.
fn protection(family: &str) -> Option<&'static str> {
    let family = family.to_lowercase();
    if family.ends_with(SYSTEM) {
        return Some("je súčasťou Windows");
    }
    let named = |part: &&str| family.contains(&part.to_lowercase());
    let mut protected = PROTECTED.iter();
    protected.find_map(|(why, parts)| parts.iter().any(&named).then_some(*why))
}

/// Názov má 3 až 50 znakov, skratka vydavateľa vždy 13.
fn is_family(family: &str) -> bool {
    family.split_once('_').is_some_and(|(name, publisher)| {
        (3..=50).contains(&name.len())
            && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            && publisher.len() == 13
            && (publisher.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}
