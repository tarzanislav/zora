//! Beh aplikácií zo Store na pozadí: voľba, ktorú má človek v Nastaveniach pri každej aplikácii.
//!
//! Microsoft jej zápis neopisuje, odčítaný je z okna Nastavenia vo Windows 11.

use serde::{Deserialize, Serialize};

/// Názvy hodnôt v registri v poradí, v akom ich má [`Background`].
pub const VALUES: [&str; 5] = [
    "DisabledByUser",
    "Disabled",
    "SleepDisabled",
    "IgnoreBatterySaver",
    "SleepIgnoreBatterySaver",
];

/// Čo o behu na pozadí hovorí register; `None` znamená, že aplikácia tam nie je a platí predvolené.
///
/// Dva zápisy sú rovnaké, keď znamenajú tú istú voľbu.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Background(pub Option<[Option<u32>; 5]>);

/// Voľba v okne Nastavenia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Never,
    Optimized,
    Always,
}

impl PartialEq for Background {
    fn eq(&self, other: &Self) -> bool {
        self.mode() == other.mode()
    }
}

impl Eq for Background {}

impl Background {
    /// Nikdy.
    pub const NEVER: Self = Self(Some([Some(1), Some(1), Some(1), Some(0), Some(0)]));

    /// O zákaze rozhoduje iba prvá hodnota, o behu bez obmedzenia štvrtá.
    pub(crate) fn mode(self) -> Mode {
        match self.0 {
            Some([Some(1), ..]) => Mode::Never,
            Some([_, _, _, Some(1), _]) => Mode::Always,
            _ => Mode::Optimized,
        }
    }
}

/// Či text môže byť rodinným menom balíka: názov, podčiarkovník a trinásť znakov vydavateľa.
pub(crate) fn is_package(text: &str) -> bool {
    text.split_once('_').is_some_and(|(name, publisher)| {
        (3..=50).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            && publisher.len() == 13
            && publisher
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}
