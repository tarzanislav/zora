//! Starnutie zoznamu. Stará verzia programu môže mať známu chybu, preto ju ZORA po čase prestane
//! inštalovať. Rozhoduje dátum overenia, nie číslo verzie.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer};

use super::Program;

/// Po koľkých dňoch ZORA upozorní a po koľkých program už nenainštaluje.
const UPDATES_ITSELF: (u32, u32) = (90, 180);
/// Program, ktorý sa sám neaktualizuje, ostane v počítači taký, aký sa nainštaloval.
const STAYS_AS_IS: (u32, u32) = (60, 120);

const DAY: u64 = 24 * 60 * 60;

/// Deň ako počet dní od 1. 1. 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub u32);

/// Ako starý je údaj o programe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    /// Dosť nový.
    Fresh,
    /// Overený už dávno, toľkoto dní. Nainštaluje sa s upozornením.
    Aging(u32),
    /// Priveľmi starý, toľkoto dní. Nenainštaluje sa.
    Expired(u32),
    /// Podľa hodín počítača sa overil až v budúcnosti, takže sa im veriť nedá.
    WrongClock,
}

impl Day {
    /// Dnešok podľa hodín počítača.
    pub fn today() -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let days = now.map_or(0, |now| now.as_secs() / DAY);
        Self(u32::try_from(days).unwrap_or(u32::MAX))
    }

    /// Prečíta deň v tvare `2026-12-23`.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        let parts: Vec<&str> = text.split('-').collect();
        let [year, month, day] = parts[..] else {
            return None;
        };
        if [year.len(), month.len(), day.len()] != [4, 2, 2] || !parts.iter().all(|p| digits(p)) {
            return None;
        }
        let (year, month, day): (u32, u32, u32) =
            (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
        let leap = |year: u32| {
            year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400)
        };
        let february = if leap(year) { 29 } else { 28 };
        let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let length = *months.get((month as usize).checked_sub(1)?)?;
        if year < 1970 || !(1..=length).contains(&day) {
            return None;
        }
        let years: u32 = (1970..year).map(|year| 365 + u32::from(leap(year))).sum();
        let before: u32 = months[..month as usize - 1].iter().sum();
        Some(Self(years + before + day - 1))
    }
}

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("čakám deň v tvare 2026-12-23"))
    }
}

impl Program {
    /// Ako starý je údaj o programe v tento deň.
    pub fn age(&self, today: Day) -> Age {
        // Deň tolerancie: overovať sa mohlo v inom časovom pásme.
        if today.0 < self.verified.0.saturating_sub(1) {
            return Age::WrongClock;
        }
        let (warn, stop) = if self.updates_itself {
            UPDATES_ITSELF
        } else {
            STAYS_AS_IS
        };
        match today.0.saturating_sub(self.verified.0) {
            days if days > stop => Age::Expired(days),
            days if days > warn => Age::Aging(days),
            _ => Age::Fresh,
        }
    }
}

impl Age {
    /// Či sa program pre svoj vek nesmie nainštalovať.
    pub fn refuses(self) -> bool {
        matches!(self, Self::Expired(_) | Self::WrongClock)
    }
}

impl fmt::Display for Age {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fresh => Ok(()),
            Self::Aging(days) => write!(
                f,
                "tento program niekto naposledy overil pred {days} dňami; novšia ZORA môže poznať jeho \
                 novšiu verziu"
            ),
            Self::Expired(days) => write!(
                f,
                "tento program niekto naposledy overil pred {days} dňami, preto ho ZORA už \
                 neinštaluje; stiahni si novšiu ZORU"
            ),
            Self::WrongClock => f.write_str(
                "hodiny počítača ukazujú skorší deň, než keď sa program overil; nastav ich a skús to \
                 znova",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_is_counted_exactly() {
        for (text, days) in [
            ("1970-01-01", 0),
            ("1972-02-29", 789),
            ("2000-02-29", 11016),
            ("2000-03-01", 11017),
            ("2026-12-23", 20810),
            ("2100-03-01", 47541),
        ] {
            assert_eq!(Day::parse(text), Some(Day(days)), "{text}");
        }
        for text in [
            "",
            "2026-12",
            "2026-13-01",
            "2026-00-10",
            "2026-02-29",
            "2100-02-29",
            "2026-04-31",
            "2026-1-1",
            "26-01-01",
            "2026-12-00",
            "1969-12-31",
            "+026-12-23",
            "2026-12-23 ",
            "2026-12-23-1",
        ] {
            assert_eq!(Day::parse(text), None, "{text}");
        }
    }
}
