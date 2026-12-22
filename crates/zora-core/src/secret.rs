//! Heslo, ktoré napísal človek.
//!
//! Typ zámerne nemá `Debug`, `Display`, `Clone` ani `Serialize`: kód, ktorý by heslo vypísal,
//! skopíroval alebo uložil, sa nepreloží. Prijať sa dá, poslať ďalej nie:
//!
//! ```
//! let secret = zora_core::secret::Secret::new("").unwrap();
//! let received: zora_core::secret::Secret = serde_json::from_str("\"\"").unwrap();
//! assert!(secret.is_empty() && received.is_empty());
//! ```
//! ```compile_fail
//! let secret = zora_core::secret::Secret::new("").unwrap();
//! println!("{secret:?}");
//! ```
//! ```compile_fail
//! let secret = zora_core::secret::Secret::new("").unwrap();
//! let copy = secret.clone();
//! ```
//! ```compile_fail
//! let secret = zora_core::secret::Secret::new("").unwrap();
//! let text = serde_json::to_string(&secret);
//! ```

use std::fmt;
use std::hint::black_box;

use serde::de::{Error, Visitor};
use serde::{Deserialize, Deserializer};

/// Najdlhšie heslo, aké Windows prijme od človeka.
const MAX: usize = 256;

/// Heslo v UTF-16 s ukončovacou nulou, teda tak, ako ho berú funkcie Windows, aby na prevod
/// nebola potrebná ďalšia kópia. Pri zahodení sa prepíše nulami.
pub struct Secret(Vec<u16>);

impl Secret {
    /// Prevezme heslo. Prázdne je povolené. Chyba je veta pre človeka a heslo v nej nie je.
    pub fn new(text: &str) -> Result<Self, &'static str> {
        let length = text.encode_utf16().count();
        if length > MAX {
            return Err("Heslo môže mať najviac 256 znakov.");
        }
        if text.contains('\0') {
            return Err("V hesle je znak, ktorý tam byť nemôže.");
        }
        // Miesto sa vyhradí naraz. Zväčšovanie by v pamäti nechalo neprepísané kópie.
        let mut units = Vec::with_capacity(length + 1);
        units.extend(text.encode_utf16());
        units.push(0);
        Ok(Self(units))
    }

    /// Či heslo nemá žiadny znak.
    pub fn is_empty(&self) -> bool {
        self.0.len() <= 1
    }

    /// Znaky hesla aj s ukončovacou nulou, iba pre volanie Windows.
    pub fn units(&self) -> &[u16] {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        // Bez toho by prekladač zápis do zahadzovanej pamäte smel vynechať.
        black_box(&mut self.0);
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text;
        impl Visitor<'_> for Text {
            type Value = Result<Secret, &'static str>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("text")
            }

            fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
                Ok(Secret::new(text))
            }
        }
        // Pôvodná chyba sa zahodí, bola by v nej aj prijatá hodnota.
        let secret = deserializer.deserialize_str(Text);
        let secret = secret.map_err(|_| D::Error::custom("Heslo nie je text."))?;
        secret.map_err(D::Error::custom)
    }
}
