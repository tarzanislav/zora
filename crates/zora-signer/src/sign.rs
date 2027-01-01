//! Zloženie dvoch podpisov vydania do jedného súboru a jeho overenie tým istým kódom, aký má ZORA.

use std::path::Path;

use zora_core::release::Release;
use zora_core::signed::{Content, Keys, Pair, open};
use zora_sign::{Odtlacok, dvojpodpis, p384, sha2, slhdsa, zotri};

use crate::System;
use crate::keys::{Kind, find, from_hex};

/// Názvy dvojíc v poradí, v akom sú v zozname kľúčov.
pub const NAMES: [&str; 2] = ["hlavny", "zalozny"];

/// Čo sa podpisuje: účel, koniec riadka a zoznam.
fn message(list: &[u8]) -> Vec<u8> {
    [Release::CONTEXT.as_bytes(), b"\n", list].concat()
}

/// Dvojica kľúčov s týmto názvom.
fn named<'k>(keys: &'k Keys, name: &str) -> Result<&'k Pair, String> {
    let index = NAMES.iter().position(|known| *known == name);
    let pair = index.and_then(|index| keys.as_slice().get(index));
    pair.ok_or_else(|| format!("dvojica kľúčov „{name}“ nie je nastavená"))
}

/// Podpíše zoznam vydania dvojicou `name` a celý výsledok overí. Podpis P-384 z hardvérového kľúča urobil
/// Windows a príde hotový ako `hardware`; bez neho sa použije kľúč zo súboru.
pub fn sign(
    system: &dyn System,
    keys: &Keys,
    name: &str,
    folder: &Path,
    list: &[u8],
    hardware: Option<&str>,
) -> Result<String, String> {
    let pair = named(keys, name)?;
    let message = message(list);
    let first = match hardware {
        Some(digits) => from_hex(digits)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("podpis P-384 z Windows musí mať 192 malých šestnástkových číslic")?,
        None => {
            let key = find(system, folder, Kind::P384, &pair.p384)?;
            sign_p384(key.secret(), &message).ok_or("podpis P-384 sa nepodaril")?
        }
    };
    let key = find(system, folder, Kind::Slhdsa, &pair.slhdsa)?;
    let mut random = [0; slhdsa::NAHODA_B];
    system.random(&mut random)?;
    let second =
        sign_slhdsa(key.secret(), &message, &random).ok_or("podpis SLH-DSA sa nepodaril")?;
    let signature = dvojpodpis::do_textu(&first, &second);
    // Podpis SLH-DSA sa overil už pri vzniku, nesedieť teda môže iba ten druhý.
    if keys.signer::<Release>(list, signature.as_bytes()) != Some(pair) {
        return Err(format!(
            "podpis P-384 nepatrí dvojici „{name}“ alebo podpisuje niečo iné"
        ));
    }
    open::<Release>(keys, list, signature.as_bytes())
        .map_err(|refusal| format!("ZORA by toto vydanie neprijala: {refusal}"))?;
    Ok(signature)
}

fn sign_p384(secret: &[u8], message: &[u8]) -> Option<[u8; 96]> {
    let mut secret: [u8; 48] = secret.try_into().ok()?;
    let digest: [u8; 48] = sha2::Sha384::z(message).try_into().ok()?;
    let signature = p384::podpis_ecdsa(&secret, &digest);
    zotri(&mut secret);
    signature
}

fn sign_slhdsa(secret: &[u8], message: &[u8], random: &[u8; slhdsa::NAHODA_B]) -> Option<Vec<u8>> {
    let mut secret: [u8; slhdsa::TAJNY_B] = secret.try_into().ok()?;
    let context = Release::CONTEXT.as_bytes();
    let signature = slhdsa::podpis(&secret, context, message, Some(random));
    zotri(&mut secret);
    signature
}

/// Overí vydanie tak ako ZORA a vráti názov dvojice, ktorá ho podpísala.
pub fn verify(keys: &Keys, list: &[u8], signature: &[u8]) -> Result<&'static str, String> {
    open::<Release>(keys, list, signature).map_err(|refusal| refusal.to_string())?;
    let signer = keys.signer::<Release>(list, signature);
    let pairs = NAMES.into_iter().zip(keys.as_slice());
    let mut same = pairs.filter(|(_, pair)| Some(*pair) == signer);
    same.next()
        .map(|(name, _)| name)
        .ok_or_else(|| "podpis nie je platný".to_owned())
}
