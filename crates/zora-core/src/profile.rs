//! Profil: výber uložený do súboru, aby sa dal použiť znova alebo na inom počítači.
//!
//! Súbor mohol napísať ktokoľvek, preto sa mu neverí. Smie v ňom byť iba to, čo by človek vedel
//! vybrať v okne, a texty prejdú tými istými pravidlami. Miesto na heslo formát nemá a súbor,
//! v ktorom heslo je, sa odmietne.
//!
//! Ako formát rozšíriť: novej voľbe môžu patriť aj iné polia než `text`, pridajú sa do [`Entry`]
//! tak ako písmeno, cesta a meno sieťového disku.
//! Staršia ZORA takú voľbu nepozná, celú ju vynechá a povie to; verzia formátu sa nemení. Zmeniť ju
//! treba, iba keď pribudne pole inde alebo sa zmení význam toho, čo staršia ZORA pozná.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Read;

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use serde_json::error::Category;

use crate::browsers::Links;
use crate::catalog::{Setting, is_valid_id};
use crate::choice::{Choice, conflict};
use crate::drive::{Field, Form, Password, Problem};
use crate::names::Named;
use crate::startup::{Item, find};

/// Podporované verzie formátu: prvá, s poľom `dennik` a s poľom `nova_verzia`. Zapíše sa najnižšia,
/// ktorá stačí, aby profilu rozumela aj staršia ZORA.
const FIRST: u64 = 1;
const WITH_DIARY: u64 = 2;
const WITH_UPDATES: u64 = 3;

/// Najväčší súbor. Profil s celým katalógom má niekoľko KB.
const MAX_FILE: usize = 64 * 1024;

/// Najdlhšie označenie voľby, aj neznámej. Program po štarte má vlastné pravidlo.
const MAX_ID: usize = 64;

/// Najdlhší názov profilu.
const MAX_NAME: usize = 40;

/// Označenie a názov toho, čo sa dá vybrať, ale v katalógu nastavení nie je: programy a aplikácie na
/// odobratie. V profile majú iba označenie.
pub type Others<'a> = &'a [(&'a str, &'a str)];

/// Uložený výber.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    /// Vzhľad okna. Či ho táto verzia má, zistí okno.
    pub look: Option<String>,
    /// Deň alebo noc; `None` znamená podľa Windows.
    pub theme: Option<Theme>,
    /// Vybrané voľby. Čo tu nie je, to vybrané nie je.
    pub choices: Vec<Choice>,
    /// Údaje o sieťovom disku, práve keď je jeho voľba vybraná.
    pub drive: Option<Address>,
    /// Či si ZORA má písať podrobný denník; `None` znamená tak, ako je nastavená v konte.
    pub diary: Option<bool>,
    /// Či smie ZORA sama zisťovať novú verziu. Zakázať to vie profil aj konto, povoliť proti kontu nie.
    pub updates: Option<bool>,
}

/// Sieťový disk v profile. Miesto na heslo tu nie je, ani na to, či ho človek napísal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Address {
    /// Písmeno disku.
    pub letter: String,
    /// Cesta k adresáru.
    pub path: String,
    /// Meno; prázdne znamená pripojiť sa údajmi, ktoré Windows už má.
    pub user: String,
}

impl Address {
    /// Overí údaje tými istými pravidlami ako okno. Čo je na tomto počítači obsadené, nerieši.
    fn check(self) -> Result<Self, Problem> {
        let form = Form {
            letter: self.letter,
            path: self.path,
            user: self.user,
            password: Password::Missing,
        };
        let drive = form.parse()?;
        Ok(Self {
            letter: char::from(drive.letter).to_string(),
            path: drive.path.into(),
            user: drive.user.map(String::from).unwrap_or_default(),
        })
    }
}

/// Svetlé alebo tmavé okno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    /// Svetlé.
    #[serde(rename = "den")]
    Day,
    /// Tmavé.
    #[serde(rename = "noc")]
    Night,
}

/// Prečítaný profil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// Overený výber.
    pub profile: Profile,
    /// Poradie a označenia volieb, ktoré táto verzia nepozná, preto v `profile` nie sú.
    pub unknown: Vec<(usize, String)>,
}

/// Celý súbor. Názvy polí sú slovenské, lebo ich číta človek.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Content {
    format: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vzhlad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rezim: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dennik: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nova_verzia: Option<bool>,
    volby: Vec<Entry>,
}

/// Jedna voľba v súbore.
#[derive(Serialize)]
struct Entry {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pismeno: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cesta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    meno: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    odkazy: Option<Links>,
    /// Či má aj polia, ktoré táto verzia nepozná. Prípustné sú iba pri voľbe, ktorú tiež nepozná.
    #[serde(skip)]
    foreign: bool,
}

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Fields(mut fields) = Fields::deserialize(deserializer)?;
        let links = fields.remove("odkazy").map(serde_json::from_value);
        let mut text = |name: &str| match fields.remove(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(D::Error::custom("")),
        };
        let valid = |id: &String| id.len() <= MAX_ID && is_valid_id(id);
        let id = text("id")?.filter(|id| valid(id) || Item::parse(id).is_some());
        Ok(Self {
            id: id.ok_or_else(|| D::Error::custom(""))?,
            text: text("text")?,
            pismeno: text("pismeno")?,
            cesta: text("cesta")?,
            meno: text("meno")?,
            odkazy: links.transpose().map_err(|_| D::Error::custom(""))?,
            foreign: !fields.is_empty(),
        })
    }
}

/// Polia, z ktorých sa žiadne neopakuje; `serde_json` by si inak potichu nechal posledné.
struct Fields(BTreeMap<String, Value>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Unique;
        impl<'de> Visitor<'de> for Unique {
            type Value = Fields;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("voľba")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = BTreeMap::new();
                while let Some((name, value)) = map.next_entry()? {
                    if fields.insert(name, value).is_some() {
                        return Err(A::Error::custom(""));
                    }
                }
                Ok(Fields(fields))
            }
        }
        deserializer.deserialize_map(Unique)
    }
}

impl Profile {
    /// Prečíta profil. Stačí jedna chyba a odmietne sa celý. Chyba je veta pre človeka: čo je zle
    /// a kde, z obsahu súboru sa v nej neukáže nič.
    pub fn read(
        file: impl Read,
        catalog: &[Setting],
        others: Others<'_>,
    ) -> Result<Loaded, String> {
        let mut bytes = Vec::new();
        let read = file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes);
        read.map_err(|error| format!("Súbor sa nedá prečítať: {error}"))?;
        if bytes.len() > MAX_FILE {
            return Err("Súbor je na profil priveľký.".to_owned());
        }
        let text = str::from_utf8(&bytes)
            .map_err(|_| "Súbor nie je v kódovaní UTF-8, ulož ho v ňom znova.".to_owned())?;
        // Poznámkový blok vie na začiatok pridať značku kódovania.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.trim().is_empty() {
            return Err("Súbor je prázdny.".to_owned());
        }

        let value: Value = serde_json::from_str(text).map_err(|error| explain(&error))?;
        if has_password(&value) {
            return Err(
                "V súbore je pole na heslo. ZORA heslá do profilu neukladá ani ich z neho \
                 nečíta. Heslo zo súboru zmaž, a ak súbor mohol vidieť niekto iný, aj zmeň."
                    .to_owned(),
            );
        }
        match value.get("format").and_then(Value::as_u64) {
            Some(FIRST..=WITH_UPDATES) => {}
            Some(newer) if newer > WITH_UPDATES => {
                return Err("Profil je z novšej ZORY a táto mu nerozumie.".to_owned());
            }
            _ => return Err("Súbor nie je profil ZORY.".to_owned()),
        }
        let content: Content = serde_json::from_str(text).map_err(|error| explain(&error))?;
        Self::check(content, catalog, others)
    }

    fn check(content: Content, catalog: &[Setting], others: Others<'_>) -> Result<Loaded, String> {
        let look = content.vzhlad;
        if look.as_ref().is_some_and(|look| !is_look(look)) {
            return Err("Názov vzhľadu v profile je neplatný.".to_owned());
        }
        let mut choices: Vec<Choice> = Vec::new();
        let mut unknown: Vec<(usize, String)> = Vec::new();
        let mut drive = None;
        for (index, entry) in content.volby.into_iter().enumerate() {
            let number = index + 1;
            let address = (entry.pismeno, entry.cesta, entry.meno);
            let Entry {
                id,
                mut text,
                foreign,
                odkazy: links,
                ..
            } = entry;
            if unknown.iter().any(|(_, other)| *other == id)
                || choices.iter().any(|other| other.id == id)
            {
                return Err(format!("Voľba č. {number} je v profile druhýkrát."));
            }
            let Some(setting) = find(catalog, &id) else {
                if let Some((_, name)) = others.iter().find(|(other, _)| *other == id) {
                    let empty = text.is_none() && links.is_none() && address == (None, None, None);
                    if foreign || !empty {
                        return Err(format!(
                            "{name} (voľba č. {number}): má v profile pole, ktoré k nej nepatrí."
                        ));
                    }
                    choices.push(Choice { id, text });
                } else {
                    unknown.push((number, id));
                }
                continue;
            };
            let is_drive = setting.drive_example().is_some();
            let mut foreign = foreign || !is_drive && address != (None, None, None);
            // Odkazy majú v profile vlastné pole, inak sa s nimi pracuje ako s textom.
            let what = setting.field().map(|field| field.name);
            if what == Some(Named::Links) {
                foreign |= text.is_some();
                text = links.as_ref().and_then(Links::to_text);
            } else {
                foreign |= links.is_some();
            }
            let problem = match (setting.field(), &text) {
                _ if foreign => "má v profile pole, ktoré k nej nepatrí.",
                (None, None) if is_drive => match address {
                    (Some(letter), Some(path), user) => {
                        let user = user.unwrap_or_default();
                        match (Address { letter, path, user }).check() {
                            Ok(address) => {
                                drive = Some(address);
                                choices.push(Choice { id, text });
                                continue;
                            }
                            Err(problem) => match problem.field {
                                Field::Letter => "písmeno disku v profile nespĺňa pravidlá.",
                                Field::Path => "cesta v profile nespĺňa pravidlá.",
                                _ => "meno v profile nespĺňa pravidlá.",
                            },
                        }
                    }
                    _ => "chýba jej v profile písmeno alebo cesta.",
                },
                (Some(_), None) if what == Some(Named::Links) => "chýba jej v profile pole odkazy.",
                (Some(_), None) => "chýba jej v profile text.",
                (None, Some(_)) => "text k nej v profile nepatrí.",
                (Some(field), Some(own)) if let Err(problem) = field.name.check(own) => {
                    // Chyba v názve cituje jeho znaky, chyba v odkazoch a adrese nič.
                    let hint = if field.name.is_in_browsers() {
                        &problem
                    } else {
                        &field.hint
                    };
                    let name = &setting.name;
                    return Err(format!(
                        "{name} (voľba č. {number}): text v profile nespĺňa pravidlá. {hint}"
                    ));
                }
                _ => {
                    choices.push(Choice { id, text });
                    continue;
                }
            };
            // Názov programu po štarte je zo súboru, nie z katalógu.
            let name = Item::parse(&id).map_or(setting.name.as_str(), |_| "Program po štarte");
            return Err(format!("{name} (voľba č. {number}): {problem}"));
        }
        let known = |choice: &Choice| catalog.iter().find(|setting| setting.id == choice.id);
        if let Some(problem) = conflict(choices.iter().filter_map(known)) {
            return Err(problem);
        }
        let profile = Self {
            look,
            theme: content.rezim,
            choices,
            drive,
            diary: content.dennik,
            updates: content.nova_verzia,
        };
        Ok(Loaded { profile, unknown })
    }

    /// Pridá sieťový disk tak, ako ho napísal človek. Chyba je veta pre neho.
    pub fn with_drive(self, drive: Option<Address>) -> Result<Self, String> {
        let drive = drive.map(Address::check).transpose();
        let drive = drive.map_err(|problem| problem.text)?;
        Ok(Self { drive, ..self })
    }

    /// Súbor s profilom ako odsadený JSON. Čo by [`Self::read`] neprečítal späť, to sa nezapíše.
    pub fn to_json(&self, catalog: &[Setting], others: Others<'_>) -> Result<String, String> {
        let entries = self.choices.iter().cloned();
        let known = |id: &str| catalog.iter().find(|setting| setting.id == id);
        let is_drive =
            |id: &str| known(id).is_some_and(|setting| setting.drive_example().is_some());
        let has_links = |id: &str| {
            let field = known(id).and_then(Setting::field);
            field.is_some_and(|field| field.name == Named::Links)
        };
        let content = Content {
            format: match (self.updates, self.diary) {
                (Some(_), _) => WITH_UPDATES,
                (None, Some(_)) => WITH_DIARY,
                (None, None) => FIRST,
            },
            dennik: self.diary,
            nova_verzia: self.updates,
            vzhlad: self.look.clone(),
            rezim: self.theme,
            volby: entries
                .map(|Choice { id, mut text }| {
                    let links = text.take_if(|_| has_links(&id));
                    let drive = self.drive.as_ref().filter(|_| is_drive(&id));
                    let user = drive.map(|drive| drive.user.clone());
                    Entry {
                        id,
                        text,
                        pismeno: drive.map(|drive| drive.letter.clone()),
                        cesta: drive.map(|drive| drive.path.clone()),
                        meno: user.filter(|user| !user.is_empty()),
                        odkazy: links.and_then(|text| Links::parse(&text).ok()),
                        foreign: false,
                    }
                })
                .collect(),
        };
        let text = serde_json::to_string_pretty(&content);
        let text = text.map_err(|error| error.to_string())? + "\n";
        let back = Self::read(text.as_bytes(), catalog, others)?;
        if back.profile != *self {
            return Err("Vo výbere je voľba, ktorú ZORA nepozná.".to_owned());
        }
        Ok(text)
    }
}

impl Loaded {
    /// Veta o vynechaných voľbách, ak nejaké sú.
    pub fn left_out(&self) -> Option<String> {
        let few = self.unknown.iter().take(5);
        let few: Vec<String> = few.map(|(number, _)| number.to_string()).collect();
        let more = self.unknown.len() - few.len();
        let more = if more > 0 {
            format!(" a ďalšie ({more})")
        } else {
            String::new()
        };
        (!few.is_empty()).then(|| {
            format!(
                "Z profilu sa vynechajú voľby, ktoré táto verzia ZORY nepozná: č. {}{more}.",
                few.join(", ")
            )
        })
    }
}

/// Overí názov profilu. Je to názov súboru bez prípony, takže cesta sa z neho poskladať nesmie.
pub fn check_name(name: &str) -> Result<(), String> {
    let length = name.chars().count();
    // Iba latinka: podobné písmeno z inej abecedy by vyzeralo ako iný, už známy profil.
    let allowed =
        |c: char| c.is_ascii_digit() || " -_".contains(c) || (c.is_alphabetic() && c < '\u{250}');
    let device = |name: &str| {
        let name = name.to_ascii_uppercase();
        let numbered = |device| {
            let number = name.strip_prefix(device).map(str::as_bytes);
            matches!(number, Some([b'0'..=b'9']))
        };
        ["CON", "PRN", "AUX", "NUL"].contains(&name.as_str()) || numbered("COM") || numbered("LPT")
    };
    let problem = if name.is_empty() {
        "Napíš názov profilu."
    } else if !name.chars().all(allowed) {
        "V názve profilu môžu byť iba písmená, číslice, medzera, pomlčka a podčiarkovník."
    } else if length > MAX_NAME {
        return Err(format!(
            "Názov profilu môže mať najviac {MAX_NAME} znakov, tento má {length}."
        ));
    } else if name.trim() != name {
        "Medzera nemôže byť na začiatku ani na konci."
    } else if device(name) {
        "Tento názov si vyhradil Windows, vyber iný."
    } else {
        return Ok(());
    };
    Err(problem.to_owned())
}

/// Tvar názvu vzhľadu. Zoznam vzhľadov má iba okno.
fn is_look(text: &str) -> bool {
    (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

/// Či je v súbore kdekoľvek pole, ktorého názov hovorí o hesle.
fn has_password(value: &Value) -> bool {
    let named = |name: &String| {
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        let name = name.to_lowercase();
        ["hesl", "hesiel", "passw", "passphrase", "pwd"]
            .iter()
            .any(|part| name.contains(part))
            || ["pass", "pin", "secret"].contains(&name.as_str())
    };
    match value {
        Value::Object(fields) => fields
            .iter()
            .any(|(name, value)| named(name) || has_password(value)),
        Value::Array(values) => values.iter().any(has_password),
        _ => false,
    }
}

/// Chyba v súbore slovami. Text z `serde_json` je po anglicky a cituje obsah.
fn explain(error: &serde_json::Error) -> String {
    let line = error.line();
    if error.classify() == Category::Data {
        format!(
            "Na riadku {line} alebo tesne nad ním niečo chýba, opakuje sa, má zlú hodnotu alebo do \
             profilu nepatrí."
        )
    } else {
        let column = error.column();
        format!("Súbor nie je platný JSON, chyba je na riadku {line} pri znaku {column}.")
    }
}
