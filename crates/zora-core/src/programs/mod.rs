//! Programy, ktoré vie ZORA nainštalovať: presná verzia, dĺžka a odtlačok každého inštalátora.
//!
//! Zoznam sú údaje. Povie, čo stiahnuť a s akými pevnými parametrami spustiť, a je zabudovaný
//! v programe. Čítanie ([`load`]) je od zabudovania oddelené, aby sa dal zoznam neskôr vydávať aj
//! zvlášť podpísaný. Zoznam má aj číslo: s nižším, než aké už v počítači bolo, skrytá časť nič
//! nenainštaluje.

mod age;
mod installed;
mod validate;

pub use age::{Age, Day};
pub use installed::{Added, Entry, Found, Identity, Presence, uninstaller};

use serde::Deserialize;

use crate::catalog::Problem;
use crate::choice::Choice;
use crate::state::required;

/// Podporovaná verzia formátu.
pub const FORMAT: u32 = 1;

/// Zoznam zabudovaný do programu: cesta v repozitári a obsah.
pub const EMBEDDED: (&str, &str) = (
    "catalog/programy.json",
    include_str!("../../../../catalog/programy.json"),
);

/// Čím sa začína označenie každého programu. Voľby počítača ani konta sa tak začínať nemôžu.
pub const PREFIX: &str = "program.";

/// Miesto v parametroch, kam patrí cieľový priečinok.
const TARGET: &str = "{target}";

/// Celý zoznam.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Programs {
    /// Verzia formátu, pozri [`FORMAT`].
    pub format: u32,
    /// Poradie zoznamu, pri každej zmene vyššie.
    pub number: u32,
    /// Programy v poradí, v akom sa ukážu a nainštalujú.
    pub programs: Vec<Program>,
}

/// Jeden program v presnej verzii.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    /// Trvalé označenie, napríklad `program.7-zip`. Ukladá sa do profilov a záznamov.
    pub id: String,
    /// Názov.
    pub name: String,
    /// Časť zoznamu, napríklad „Video a zvuk“. Programy jednej časti idú za sebou.
    pub section: String,
    /// Kto program vydáva.
    pub publisher: String,
    /// Licencia a pre koho je zadarmo.
    pub license: String,
    /// Stránka programu.
    pub website: String,
    /// Čo program robí.
    pub description: String,
    /// Na čo si dať pozor, napríklad služba, ktorú program pridá.
    pub side_effect: String,
    /// Presná verzia, ktorú po inštalácii ukáže zoznam nainštalovaných programov.
    pub version: String,
    /// Deň, keď niekto overil súbor aj inštaláciu.
    pub verified: Day,
    /// Odkiaľ sa súbor stiahne.
    pub url: String,
    /// Presná dĺžka súboru v bajtoch.
    pub size: u64,
    /// Koľko megabajtov zaberie nainštalovaný program.
    pub disk: u32,
    /// Odtlačok súboru, 64 šestnástkových číslic.
    pub sha256: String,
    /// Druh inštalátora.
    pub kind: Kind,
    /// Parametre tichej inštalácie pre všetky kontá. `{target}` nahradí cieľový priečinok.
    pub parameters: String,
    /// Parametre tichého odinštalovania. Pri MSI chýbajú, tie dopĺňa ZORA.
    #[serde(deserialize_with = "required")]
    pub uninstall: Option<String>,
    /// Cieľový priečinok v `Program Files`.
    pub folder: String,
    /// Ako program spoznať medzi nainštalovanými.
    pub installed: Identity,
    /// Či sa program po inštalácii aktualizuje sám.
    pub updates_itself: bool,
    /// Koľko minút smie inštalácia trvať.
    pub minutes: u32,
    /// Meno v podpise súboru, ak je podpísaný. Porovnáva ho kontrola zoznamu, nie program: v počítači
    /// rozhoduje odtlačok, a ten je prísnejší.
    #[serde(deserialize_with = "required")]
    pub signer: Option<String>,
}

/// Druh inštalátora. Určuje, ktoré parametre musí zoznam obsahovať.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Balík služby Windows Installer. Tiché spustenie doplní ZORA.
    Msi,
    /// Inno Setup.
    Inno,
    /// Nullsoft (NSIS).
    Nullsoft,
    /// Iný program `.exe`.
    Exe,
}

impl Program {
    /// Názov súboru inštalátora: v priečinku `Zora-programy` aj v chránenom priečinku.
    pub fn file_name(&self) -> String {
        let name = self.id.strip_prefix(PREFIX).unwrap_or(&self.id);
        let end = if self.kind == Kind::Msi { "msi" } else { "exe" };
        format!("{name}-{}.{end}", self.version)
    }

    /// Názov aj s verziou.
    pub fn title(&self) -> String {
        format!("{} {}", self.name, self.version)
    }

    /// Parametre s doplneným cieľovým priečinkom.
    pub fn parameters(&self, target: &str) -> String {
        self.parameters.replace(TARGET, target)
    }

    /// Veľkosť súboru pre človeka.
    pub fn megabytes(&self) -> String {
        let tenths = self.size.div_ceil(100_000);
        format!("{},{} MB", tenths / 10, tenths % 10)
    }

    /// Či taký záznam vznikne inštaláciou práve tejto verzie. Balík MSI má vlastný kód, pod ktorým sa
    /// zapíše; podobný balík, ktorý už v počítači bol, sa tak neoznačí za program od ZORY.
    pub fn installs(&self, entry: &Entry) -> bool {
        self.kind != Kind::Msi || self.installed.is_key(&entry.key)
    }

    /// Server, z ktorého sa súbor sťahuje, a cesta na ňom.
    pub fn address(&self) -> Option<(&str, &str)> {
        let rest = self.url.strip_prefix("https://")?;
        Some(rest.split_at(rest.find('/')?))
    }
}

/// Prečíta a overí zoznam. Stačí jedna chyba a nevráti sa žiadny program.
pub fn load(file: &str, text: &str) -> Result<Programs, Vec<Problem>> {
    let problem = |line, message| {
        vec![Problem {
            file: file.to_owned(),
            setting: None,
            line,
            message,
        }]
    };
    let list: Programs = serde_json::from_str(text).map_err(|error| {
        let line = Some(error.line());
        problem(line, format!("súbor sa nedá prečítať: {error}"))
    })?;
    if list.format != FORMAT {
        let message = format!("neznáma verzia formátu {}, čakám {FORMAT}", list.format);
        return Err(problem(None, message));
    }
    let problems = validate::validate(file, &list);
    if problems.is_empty() {
        Ok(list)
    } else {
        Err(problems)
    }
}

/// Oddelí programy od volieb. Neznámy alebo opakovaný program a program s textom je chyba.
pub fn separate(
    programs: &[Program],
    choices: Vec<Choice>,
) -> Result<(Vec<&Program>, Vec<Choice>), String> {
    let (wanted, others): (Vec<Choice>, Vec<Choice>) =
        (choices.into_iter()).partition(|choice| choice.id.starts_with(PREFIX));
    let mut found: Vec<&Program> = Vec::new();
    for Choice { id, text } in wanted {
        let program = programs.iter().find(|program| program.id == id);
        let program = program.filter(|_| text.is_none() && found.iter().all(|p| p.id != id));
        found.push(program.ok_or_else(|| format!("Program {id} ZORA nepozná alebo je dvakrát"))?);
    }
    Ok((found, others))
}

/// Prečíta zoznam zabudovaný v programe.
pub fn embedded() -> Result<Programs, Vec<Problem>> {
    load(EMBEDDED.0, EMBEDDED.1)
}
