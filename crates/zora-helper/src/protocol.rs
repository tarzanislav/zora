//! Reč medzi oknom a skrytou časťou: štyri bajty dĺžky (najnižší prvý) a JSON.
//!
//! Čítanie je prísne na oboch stranách. Neznáma, poškodená, prázdna alebo pridlhá správa aj iná
//! verzia sú chyba a tá spojenie vždy ukončí; nič sa neopravuje ani neháda.

use std::io::{self, ErrorKind, Read};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zora_core::choice::Choice;
use zora_core::record::Change;
use zora_core::state::State;

use crate::Link;

/// Verzia reči. Obe časti sú ten istý súbor, takže iná znamená, že na druhej strane nie je ZORA.
pub const VERSION: u32 = 6;

/// Najdlhšia správa pre skrytú časť: stačí na stovky volieb.
pub const MAX_REQUEST: u32 = 64 * 1024;

/// Najdlhšia správa pre okno. Zmeny jednej voľby sú časťou záznamu, ktorý má najviac 4 MB.
pub const MAX_REPLY: u32 = 5 * 1024 * 1024;

/// Všetko, čo skrytá časť prijme. Za jeden beh vykoná práve jednu žiadosť.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Request {
    /// Nastav tieto voľby a nainštaluj tieto programy. Programy sú medzi voľbami, spozná ich podľa
    /// vlastného zoznamu.
    Set(Vec<Choice>),
    /// Vráť posledné zmeny počítača.
    Undo {
        /// Číslo záznamu, ktorý chce okno vrátiť. Je to iba poistka: ktorý záznam je posledný, zistí
        /// skrytá časť sama a pri inom čísle nevráti nič.
        record: u64,
        /// Po pokuse o vrátenie záznam zmaž, aj keď sa niečo vrátiť nepodarilo.
        close: bool,
    },
    /// Odinštaluj tieto programy. Každý musí mať záznam, že ho pridala ZORA.
    Uninstall(Vec<String>),
}

/// Správy skrytej časti. Rovnakými hlási priebeh aj časť, ktorú vykoná okno samo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reply {
    /// Beží a čaká na žiadosť.
    Ready,
    /// Žiadosť sa nevykonala; text je dôvod.
    Refused(String),
    /// Beh sa zapisuje pod týmto číslom.
    Record(u64),
    /// Začína sa voľba s týmto označením.
    Started(String),
    /// Voľba je hotová.
    Set(SetResult),
    /// Jedno miesto je vrátené.
    Undone(UndoResult),
    /// Človek má v okienku skrytej časti potvrdiť zoznam programov.
    Confirming,
    /// Pošli obsah programu s týmto označením. Odpoveďou sú holé bajty presne v dĺžke zo zoznamu. Keď ju
    /// zoznam iba ohraničuje, je pred nimi v ôsmich bajtoch, najnižší prvý.
    Content(String),
    /// S programom je hotovo.
    Program(ProgramResult),
    /// Všetko je hotové.
    Finished,
}

/// Ako dopadlo nastavenie jednej voľby.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetResult {
    /// Označenie voľby.
    pub setting: String,
    /// Výsledok.
    pub report: SetReport,
    /// Dôvody, prečo sa niektoré časti vynechali.
    pub left_out: Vec<String>,
}

/// Výsledok nastavenia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum SetReport {
    /// Zmenené a overené.
    Changed(Vec<Change>),
    /// Už bolo nastavené.
    AlreadySet,
    /// Tohto počítača sa netýka.
    NotApplicable(String),
    /// Stav sa nedal zistiť, nič sa nezmenilo.
    Unknown(String),
    /// Nepodarilo sa.
    Failed {
        /// Dôvod.
        reason: String,
        /// Či je všetko tak ako predtým. Ak nie, položka ostáva v zázname.
        restored: bool,
    },
    /// ZORA sa o zmenu ani nepokúsila, napríklad preto, že človek nepotvrdil práva správcu.
    Skipped(String),
}

/// Ako dopadol jeden program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramResult {
    /// Označenie programu.
    pub program: String,
    /// Výsledok.
    pub report: ProgramReport,
}

/// Výsledok inštalácie alebo odinštalovania.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProgramReport {
    /// Nainštalovaný a nájdený v správnej verzii.
    Installed {
        /// Nainštalovaná verzia.
        version: String,
        /// Či inštalátor žiada reštart.
        restart: bool,
    },
    /// Už v počítači je, ZORA ho nechala tak. Text je jeho verzia, ak sa dá zistiť.
    Present(Option<String>),
    /// Odinštalovaný.
    Removed {
        /// Či odinštalátor žiada reštart.
        restart: bool,
    },
    /// Medzi nainštalovanými už nie je, stačilo naň zabudnúť.
    Gone,
    /// Nepodarilo sa.
    Failed(String),
    /// ZORA sa o to ani nepokúsila.
    Skipped(String),
}

/// Ako dopadlo vrátenie jedného miesta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoResult {
    /// Označenie voľby.
    pub setting: String,
    /// Zmena zo záznamu, ktorá sa vracala.
    pub change: Change,
    /// Výsledok.
    pub report: UndoReport,
}

/// Výsledok vrátenia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UndoReport {
    /// Pôvodný stav je obnovený a overený.
    Restored,
    /// Pôvodný spôsob spúšťania služby platí, ale spustiť sa ju nepodarilo; text je dôvod.
    NotStarted(String),
    /// Pôvodný stav už platil.
    AlreadyOriginal,
    /// Medzitým to zmenil niekto iný na tento stav; ZORA to nechala tak.
    ChangedByOther(State),
    /// Na počítači to už nie je alebo to teraz určuje niekto iný; text je dôvod.
    Absent(String),
    /// Položka nezodpovedá katalógu.
    Rejected(String),
    /// Nepodarilo sa.
    Failed(String),
}

impl UndoReport {
    /// Či je s položkou hotovo. Ak nie, záznam ostáva a vrátenie sa dá skúsiť znova.
    pub fn is_settled(&self) -> bool {
        !matches!(self, Self::Rejected(_) | Self::Failed(_))
    }
}

/// Obal každej správy.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u32,
    message: T,
}

fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason.into())
}

/// Pošle správu; celá musí odísť do `time`.
pub fn send<T: Serialize>(link: &mut dyn Link, time: Duration, message: &T) -> io::Result<()> {
    let mut frame = vec![0; 4];
    let version = VERSION;
    serde_json::to_writer(&mut frame, &Envelope { version, message })?;
    let length = u32::try_from(frame.len() - 4).map_err(|_| invalid("správa je pridlhá"))?;
    frame[..4].copy_from_slice(&length.to_le_bytes());
    link.limit(time);
    link.write_all(&frame)
}

/// Prijme správu dlhú najviac `max` bajtov; celá musí prísť do `time`.
pub fn receive<T: DeserializeOwned>(
    link: &mut dyn Link,
    time: Duration,
    max: u32,
) -> io::Result<T> {
    /// Verzia sa číta prvá, aby iná verzia nevyzerala ako poškodená správa.
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    link.limit(time);
    let mut length = [0; 4];
    link.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if length == 0 || length > max {
        return Err(invalid(format!("správa má neprípustnú dĺžku {length}")));
    }
    // Pamäť rastie až s bajtmi, ktoré naozaj prišli; ohlásenej dĺžke sa neverí.
    let mut text = Vec::new();
    link.take(u64::from(length)).read_to_end(&mut text)?;
    if text.len() != length as usize {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    let unreadable = |error| invalid(format!("správa sa nedá prečítať: {error}"));
    let header: Header = serde_json::from_slice(&text).map_err(unreadable)?;
    if header.version != VERSION {
        return Err(invalid(format!("neznáma verzia správy {}", header.version)));
    }
    let envelope: Envelope<T> = serde_json::from_slice(&text).map_err(unreadable)?;
    Ok(envelope.message)
}
