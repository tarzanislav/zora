//! Súbor Dohľadu: pevné stĺpce, vynútený zápis pri dôležitých riadkoch a strop veľkosti.

use std::fs::File;
use std::io::Write;
use std::time::Duration;

use zora_core::comparison::Moment;

use crate::files::Slow;

/// Začiatok názvu súboru.
pub const PREFIX: &str = "dohlad";
/// Koľko súborov sa uchová.
pub const KEEP: usize = 10;
/// Najväčší súbor v bajtoch.
pub const LIMIT: usize = 5 * 1024 * 1024;
/// Koľko z neho ostáva na dôležité riadky a na koniec.
const RESERVE: usize = 512 * 1024;
/// Ako často sa zápis vynúti, keď nič dôležité neprišlo, v milisekundách.
const SYNC: u64 = 2000;
/// Ako dlho sa na konci čaká na kópiu vedľa programu.
const PATIENCE: Duration = Duration::from_secs(3);

/// Posledný riadok, ak sa Dohľad skončil normálne.
pub const END: &str = "Koniec Dohľadu.";

/// Ako veľmi na riadku záleží.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// Na disk sa dostane do dvoch sekúnd.
    Plain,
    /// To isté, ale má miesto aj v plnom súbore.
    Kept,
    /// Má miesto aj v plnom súbore a na disku má byť hneď, aj keby potom vypadol prúd.
    Vital,
}

/// Kam sa píše. Keď sa na niektoré miesto zapísať nedá, druhému to neprekáža.
#[derive(Debug)]
pub struct Output {
    main: Option<File>,
    copy: Option<Slow>,
    limit: usize,
    size: usize,
    /// Či v profile konta čaká niečo na vynútený zápis a kedy bol naposledy.
    unsaved: bool,
    saved: u64,
    full: bool,
}

impl Output {
    /// `main` je súbor v profile konta, `copy` kópia vedľa programu.
    pub fn new(main: Option<File>, copy: Option<Slow>) -> Self {
        Self::with_limit(main, copy, LIMIT)
    }

    /// Ako [`Self::new`], ale s iným stropom.
    pub fn with_limit(main: Option<File>, copy: Option<Slow>, limit: usize) -> Self {
        Self {
            main,
            copy,
            limit,
            size: 0,
            unsaved: false,
            saved: 0,
            full: false,
        }
    }

    /// Riadok na začiatok súboru, bez stĺpcov.
    pub fn head(&mut self, line: &str) {
        self.write(line, false);
    }

    /// Riadok so stĺpcami: čas od štartu Windows, svetový čas, zdroj, druh a text.
    pub fn line(&mut self, at: Moment, source: &str, kind: &str, text: &str, weight: Weight) {
        let line = format!(
            "{:>11}  {}  {source:<8} {kind:<9} {text}",
            at.uptime,
            utc(at.time)
        );
        let vital = weight == Weight::Vital;
        let room = if weight != Weight::Plain {
            self.limit
        } else {
            self.limit.saturating_sub(RESERVE.min(self.limit / 4))
        };
        if self.size + line.len() + 2 > room {
            if !std::mem::replace(&mut self.full, true) {
                self.write(
                    "Súbor je plný, ďalej sú v ňom iba dôležité riadky a koniec.",
                    true,
                );
            }
            return;
        }
        self.write(&line, vital);
        if vital {
            self.save(at.uptime);
        }
    }

    /// Volá sa raz za chvíľu: bežné riadky sa na disk vynútia, iba keď nejaké pribudli.
    pub fn settle(&mut self, now: u64) {
        if self.unsaved && now.saturating_sub(self.saved) >= SYNC {
            self.save(now);
        }
    }

    fn save(&mut self, now: u64) {
        if let Some(file) = &self.main {
            // Nepodarený zápis nič nemení, riadky už Windows má.
            let _ = file.sync_data();
        }
        self.unsaved = false;
        self.saved = now;
    }

    fn write(&mut self, line: &str, vital: bool) {
        let line = format!("{}\r\n", line.trim_end());
        self.size += line.len();
        self.unsaved = true;
        if let Some(file) = &mut self.main
            && file.write_all(line.as_bytes()).is_err()
        {
            self.main = None;
        }
        if let Some(copy) = &self.copy {
            copy.send(line, vital);
        }
    }

    /// Posledný riadok; súbory sa zavrú, aby kľúč s programom mohol odísť.
    pub fn end(mut self, at: Moment) {
        self.line(at, "dohľad", "koniec", END, Weight::Vital);
        self.main = None;
        if let Some(copy) = self.copy {
            copy.finish(PATIENCE);
        }
    }
}

/// Svetový čas z milisekúnd od roku 1970, napríklad `2026-12-28 15:36:05.123`.
pub fn utc(time: u64) -> String {
    let (days, rest) = (time / 86_400_000, time % 86_400_000);
    let [year, month, day] = date(days);
    let (hour, minute) = (rest / 3_600_000, rest / 60_000 % 60);
    let (second, thousandth) = (rest / 1000 % 60, rest % 1000);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{thousandth:03}")
}

/// Dátum z počtu dní od roku 1970. Roky sa počítajú od marca, priestupný deň je tak vždy posledný.
fn date(days: u64) -> [u64; 3] {
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    [era * 400 + year + next, month, day]
}

/// Milisekundy od roku 1970 zo svetového času, ako ho píše Windows: `2026-12-28T15:36:05.1234567Z`.
pub fn parse_utc(text: &str) -> Option<u64> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let (time, part) = time.split_once('.').unwrap_or((time, "0"));
    let numbers = |text: &str, separator| -> Option<[u64; 3]> {
        let parts: Result<Vec<u64>, _> = text.split(separator).map(str::parse).collect();
        parts.ok()?.try_into().ok()
    };
    let ([year, month, day], [hour, minute, second]) = (numbers(date, '-')?, numbers(time, ':')?);
    let sane =
        (1970..10_000).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    if !sane || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let (era, rest) = (year / 400, year % 400);
    let days = era * 146_097 + rest * 365 + rest / 4 - rest / 100 + (153 * month + 2) / 5 + day - 1;
    let part: String = part.chars().chain("00".chars()).take(3).collect();
    let seconds = (days - 719_468) * 86_400 + hour * 3600 + minute * 60 + second;
    Some(seconds * 1000 + part.parse::<u64>().ok()?)
}

/// Trvanie pre človeka.
pub fn lasted(milliseconds: u64) -> String {
    match milliseconds {
        0..10_000 => format!("{},{} s", milliseconds / 1000, milliseconds / 100 % 10),
        10_000..120_000 => format!("{} s", milliseconds / 1000),
        120_000..7_200_000 => format!("{} min", milliseconds / 60_000),
        _ => format!(
            "{} h {} min",
            milliseconds / 3_600_000,
            milliseconds / 60_000 % 60
        ),
    }
}
