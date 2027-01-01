//! Podpisovanie v skúškach; používajú ho aj skúšky novej verzie. Podpisy sú skutočné, kľúče vzniknú pri
//! každom behu nanovo a nikam sa neukladajú.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::Read;
use std::sync::{Mutex, OnceLock, PoisonError};

use zora_core::signed::{Digest, Digests};
use zora_core::system::SystemError;
use zora_sign::dvojpodpis::TajneKluce;
use zora_sign::{Odtlacok, sha2};

/// Odtlačky počítané bez Windows.
pub struct Plain;

impl Digests for Plain {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let mut bytes = Vec::new();
        data.read_to_end(&mut bytes)
            .map_err(|error| SystemError::Other(error.to_string()))?;
        Ok((bytes.len() as u64, Digest(digest(&bytes))))
    }
}

pub fn digest(data: &[u8]) -> [u8; 32] {
    sha2::Sha256::z(data).try_into().unwrap()
}

pub fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Dvojica kľúčov aj s tajnou časťou.
pub struct Signer {
    secret: TajneKluce,
    /// Podpis trvá pol sekundy a skúšky sa opakujú, preto sa pamätá.
    done: Mutex<HashMap<(String, Vec<u8>), String>>,
}

impl Signer {
    pub fn new() -> Self {
        let random = RandomState::new();
        let numbers: Vec<u8> = (0..13)
            .flat_map(|n| random.hash_one(n).to_le_bytes())
            .collect();
        Self {
            secret: TajneKluce::z_nahody(&numbers.try_into().unwrap()),
            done: Mutex::default(),
        }
    }

    /// Súbor podpisu zoznamu na tento účel.
    pub fn sign_for(&self, context: &str, list: &[u8]) -> String {
        let what = (context.to_owned(), list.to_owned());
        let done = || self.done.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(signature) = done().get(&what) {
            return signature.clone();
        }
        let signature = self.secret.podpis(context, list, &[7; 16]).unwrap();
        done().insert(what, signature.clone());
        signature
    }

    /// Súbor podpisu zoznamu vydania.
    pub fn sign(&self, list: &[u8]) -> String {
        self.sign_for("ZORA vydanie v1", list)
    }

    /// Oba verejné kľúče, P-384 a SLH-DSA.
    pub fn public(&self) -> (String, String) {
        self.secret.verejne()
    }
}

/// Súbor s verejnými kľúčmi.
pub fn keys_file(main: (String, String), backup: (String, String)) -> String {
    format!(
        "# pre ľudí\nhlavny-p384: {}\nhlavny-slhdsa: {}\nzalozny-p384: {}\nzalozny-slhdsa: {}\n",
        main.0, main.1, backup.0, backup.1
    )
}

/// Hlavná a záložná dvojica, spoločné pre celý beh.
pub fn pair() -> (&'static Signer, &'static Signer) {
    static PAIR: OnceLock<(Signer, Signer)> = OnceLock::new();
    let (main, backup) = PAIR.get_or_init(|| (Signer::new(), Signer::new()));
    (main, backup)
}
