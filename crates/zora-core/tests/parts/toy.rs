//! Napodobnené podpisy; používajú ich aj skúšky novej verzie.

use std::hash::{BuildHasher, RandomState};
use std::io::Read;

use zora_core::signed::{Crypto, Digest, PublicKey, Signature};
use zora_core::system::SystemError;

/// Napodobnený výpočet. Odtlačok závisí od každého bajtu a podpis vie vytvoriť, kto pozná kľúč.
pub struct Toy;

pub fn mix(data: &[u8]) -> [u8; 32] {
    let mut state = [0x9e37_79b9_7f4a_7c15_u64, 1, 2, 3];
    for (index, byte) in data.iter().enumerate() {
        let lane = index % 4;
        state[lane] = (state[lane] ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        state[(lane + 1) % 4] ^= state[lane].rotate_left(29);
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (state[index / 8] >> (8 * (index % 8))) as u8;
    }
    bytes
}

impl Crypto for Toy {
    fn sha256(&self, data: &mut dyn Read) -> Result<(u64, Digest), SystemError> {
        let mut bytes = Vec::new();
        data.read_to_end(&mut bytes)
            .map_err(|error| SystemError::Other(error.to_string()))?;
        Ok((bytes.len() as u64, Digest(mix(&bytes))))
    }

    fn verify(
        &self,
        key: &PublicKey,
        message: &Digest,
        signature: &Signature,
    ) -> Result<bool, SystemError> {
        Ok(toy_signature(key, message) == *signature)
    }
}

fn toy_signature(key: &PublicKey, message: &Digest) -> Signature {
    let half = mix(&[key.0.as_slice(), &message.0].concat());
    Signature([half, mix(&half)].concat().try_into().unwrap())
}

/// Nový kľúč pri každej skúške.
pub fn new_key() -> PublicKey {
    let random = RandomState::new();
    let numbers: Vec<u8> = (0..8)
        .flat_map(|n| random.hash_one(n).to_le_bytes())
        .collect();
    PublicKey(numbers.try_into().unwrap())
}

pub fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Riadok, ktorým `key` podpíše zoznam.
pub fn line(key: &PublicKey, list: &[u8]) -> String {
    let signature = toy_signature(key, &Digest(mix(list)));
    format!("{} {}\n", text(&mix(&key.0)), text(&signature.0))
}
