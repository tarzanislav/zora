//! Dva podpisy vydania naraz: ECDSA P-384 so SHA-384 a SLH-DSA-SHA2-128s. Platia, iba keď sedia oba.
//!
//! Moduly sú bez jedinej zmeny prevzaté z vlastného projektu ORCHIDEA (pôvod a commit sú
//! v `docs/kniznice.md`), preto majú slovenské názvy. **Tu sa neupravujú**: oprava ide najprv tam
//! a potom sa prevezme celý súbor. Vlastný je iba tento súbor; je v ňom to, čo moduly čakajú od svojho
//! balíka, a výnimky z pravidiel ZORY, aby sa súbory nemuseli meniť.
//!
//! V ZORE sa volá [`dvojpodpis::over`], tajnú časť používa iba nástroj vlastníka.

#[allow(missing_docs)]
#[rustfmt::skip]
pub mod dvojpodpis;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod ec;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod hmac;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod p384;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod sha2;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod slhdsa;
#[allow(missing_docs)]
#[rustfmt::skip]
pub mod velke;

/// Odtlačok so spoločným rozhraním.
pub trait Odtlacok: Clone {
    /// Dĺžka výsledku v bajtoch.
    const DLZKA: usize;
    /// Dĺžka bloku v bajtoch.
    const BLOK: usize;
    /// Začiatok výpočtu.
    fn novy() -> Self;
    /// Ďalšia časť údajov.
    fn pridaj(&mut self, data: &[u8]);
    /// Výsledok.
    fn hotovo(self) -> Vec<u8>;

    /// Odtlačok celých údajov naraz.
    fn z(data: &[u8]) -> Vec<u8> {
        let mut odtlacok = Self::novy();
        odtlacok.pridaj(data);
        odtlacok.hotovo()
    }
}

/// Porovná bajty za rovnaký čas, nech sa líšia kdekoľvek.
pub fn rovnake(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |rozdiel, (x, y)| rozdiel | (x ^ y)) == 0
}

/// Prepíše tajné bajty nulami. Kópie, ktoré si prekladač nechal v registroch alebo na zásobníku, prepísať
/// nevie.
pub fn zotri(bajty: &mut [u8]) {
    bajty.fill(0);
    std::hint::black_box(bajty);
}

/// Skúška v `p384.rs` si od modulu, ktorý ZORA neprevzala, pýta bod inej krivky. Spočíta ho `ec`.
#[cfg(test)]
mod p256 {
    pub fn verejny_kluc(tajny: &[u8; 32]) -> Vec<u8> {
        let (x, y) = crate::ec::nasobok_p256(tajny, None).unwrap();
        [&[4], &x[..], &y].concat()
    }
}
