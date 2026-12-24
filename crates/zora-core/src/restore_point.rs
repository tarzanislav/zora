//! Bod obnovenia pred zmenami počítača: čo sa o ňom číta a kedy je ešte čerstvý.
//!
//! Windows nový bod potichu vynechá, keď za posledných 24 hodín už nejaký vznikol, a aj vtedy hlási
//! úspech. O tom, či bod naozaj vznikol, preto rozhoduje iba zoznam bodov.

use serde::{Deserialize, Serialize};

use crate::catalog::{Operation, Setting, SpecialOperation};
use crate::programs::Day;
use crate::state::required;

const MINUTE: u64 = 60 * 1000;
const DAY: u64 = 24 * 60 * MINUTE;

/// Ochrana disku s Windows a jej posledný bod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protection {
    /// Či je ochrana disku zapnutá. Bez nej body nevznikajú; prvý bod ju vie zapnúť aj sám.
    pub on: bool,
    /// Či je v zozname bod mladší ako 24 hodín. `None`: nesleduje sa, alebo sa bez práv správcu zistiť
    /// nedá.
    #[serde(deserialize_with = "required")]
    pub point: Option<bool>,
}

/// Bod v zozname Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    /// Poradové číslo; novší ho má vždy vyššie.
    pub number: u32,
    /// Kedy vznikol, v milisekundách od roku 1970.
    pub created: u64,
}

/// Posledný bod, ak je mladší ako 24 hodín. Bod z budúcnosti sa neráta, hodiny sa medzitým posunuli.
pub fn fresh(points: &[Point], now: u64) -> Option<Point> {
    let newest = points.iter().max_by_key(|point| point.number)?;
    let fresh = newest.created < now + MINUTE && newest.created + DAY > now;
    fresh.then_some(*newest)
}

/// Či po volaní Windows naozaj pribudol nový bod.
pub fn is_added(before: &[Point], after: &[Point]) -> bool {
    let newest = |points: &[Point]| points.iter().map(|point| point.number).max();
    newest(after) > newest(before)
}

/// Čas, ako ho píše WMI, napríklad `20261223101500.000000-000`, v milisekundách od roku 1970. Posledné
/// číslo je posun od svetového času v minútach.
pub fn parse_time(text: &str) -> Option<u64> {
    let (time, offset) = (text.get(..14)?, text.get(21..)?);
    let part = |from: usize| time.get(from..from + 2);
    let day = format!("{}-{}-{}", time.get(..4)?, part(4)?, part(6)?);
    let number = |from| part(from)?.parse::<u64>().ok();
    let minutes = number(8)? * 60 + number(10)?;
    let local = u64::from(Day::parse(&day)?.0) * DAY + minutes * MINUTE + number(12)? * 1000;
    local.checked_add_signed(offset.parse::<i64>().ok()?.checked_mul(-60_000)?)
}

impl Setting {
    /// Či voľba iba vytvára bod obnovenia. Taká ide prvá a sama osebe počítač nemení.
    pub fn is_restore_point(&self) -> bool {
        matches!(
            self.operations[..],
            [Operation::Special(SpecialOperation::RestorePoint)]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn point(number: u32, age: u64) -> Point {
        let created = NOW - age;
        Point { number, created }
    }

    #[test]
    fn only_the_newest_point_from_the_last_day_counts() {
        assert_eq!(fresh(&[], NOW), None);
        assert_eq!(fresh(&[point(3, DAY)], NOW), None);
        let young = point(4, DAY - 1);
        assert_eq!(fresh(&[young, point(3, 5 * DAY)], NOW), Some(young));
        // Hodiny sa posunuli dozadu, bod je „z budúcnosti“.
        let future = Point {
            number: 5,
            created: NOW + DAY,
        };
        assert_eq!(fresh(&[young, future], NOW), None);
    }

    #[test]
    fn new_point_is_told_by_its_number() {
        let (old, new) = (point(3, DAY), point(5, 0));
        assert!(is_added(&[], &[old]) && is_added(&[old], &[old, new]));
        // Windows vrátil úspech, ale nič nepridal; alebo starý bod medzitým zmazal.
        assert!(!is_added(&[old], &[old]) && !is_added(&[old], &[]));
        assert!(!is_added(&[], &[]) && !is_added(&[old, new], &[new]));
    }

    #[test]
    fn time_of_the_list_is_read_exactly() {
        let time = 1_798_020_900_000;
        for text in [
            "20261223101500.000000-000",
            "20261223101500.123456+000",
            "20261223111500.000000+060",
            "20261223051500.000000-300",
        ] {
            assert_eq!(parse_time(text), Some(time), "{text}");
        }
        for text in [
            "",
            "20261223101500",
            "20261323101500.000000-000",
            "2026122310150x.000000-000",
            "20261223101500.000000",
            "ž0261223101500.000000-000",
        ] {
            assert_eq!(parse_time(text), None, "{text}");
        }
    }
}
