//! Program bez pevného odtlačku. Jeho vydavateľ má iba adresu bez čísla verzie a súbor na nej pri každom
//! vydaní vymení, takže odtlačok by o pár dní prestal platiť. Rozhoduje preto podpis a údaje v balíku MSI,
//! v tomto poradí: dĺžka → platný podpis → kto podpísal a kto za neho ručí → pridaná značka → výrobok,
//! kódy, procesor a verzia.
//!
//! Záruka je slabšia, taký súbor vopred nikto nevyskúšal. Výnimku má preto jediný program a ktorý to je,
//! určuje tento kód. Zoznam ju inému dať nemôže.

use std::cmp::Ordering;
use std::io::{self, Read};
use std::ops::RangeInclusive;

use serde::Deserialize;

use super::installed::{numbers, package_code};
use super::{Kind, Program, Programs};

/// Jediný program s touto výnimkou: označenie, server, meno v podpise, odtlačok kľúča certifikačnej
/// autority (DigiCert Trusted Root G4) a kód, ktorý majú spoločný všetky verzie balíka.
const ONLY: [&str; 5] = [
    "program.chrome",
    "dl.google.com",
    "Google LLC",
    "0246ff506d85b48538f7bbf4f4f8cebc022c488f976760d216a4725adc4cde72",
    "{C1DFDF69-5945-32F2-A35E-EE94C99C7CF4}",
];

/// Za touto značkou hľadá inštalátor Google na konci balíka svoje nastavenia: dva bajty dĺžky a text
/// `názov=hodnota&…`. Podpis ju nechráni. Kto ju dopíše medzi nuly na konci súboru, podpis nepokazí,
/// a predsa určí, čo sa nainštaluje a kto bude Chrome na diaľku spravovať.
const MARK: &[u8] = b"Gact2.0Omaha";
/// Najdlhšia značka aj s dĺžkou a textom.
const MARK_REACH: usize = MARK.len() + 2 + 0xFFFF;
/// Po koľkých bajtoch sa značka hľadá.
const CHUNK: usize = 1 << 20;

/// Pravidlá namiesto odtlačku.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Latest {
    /// Adresa súboru pre procesory ARM; `url` programu je pre x64.
    pub url_arm64: String,
    /// Najmenšia a najväčšia dĺžka súboru v bajtoch.
    pub sizes: [u64; 2],
    /// Názov výrobku v balíku.
    pub product: String,
    /// Výrobca v balíku.
    pub manufacturer: String,
    /// Odtlačok SHA-256 verejného kľúča certifikačnej autority, cez ktorú musí ísť podpis aj jeho časová
    /// pečiatka. Samotné meno nestačí: konto si vie pridať vlastnú dôveryhodnú autoritu a podpísať sa
    /// hocijakým. Je to kľúč, nie certifikát, lebo k tomu istému kľúču býva certifikátov viac a ktorý
    /// z nich Windows použije, závisí od počítača.
    pub authority: String,
    /// Procesor tohto počítača, pozri [`Programs::on`]. V zozname nie je.
    #[serde(skip)]
    pub processor: Processor,
}

/// Pre aký procesor je Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Processor {
    /// Intel a AMD.
    #[default]
    X64,
    /// ARM.
    Arm64,
}

/// Platný podpis súboru, ako ho overil Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// Meno, komu certifikát patrí.
    pub name: String,
    /// Organizácia v certifikáte.
    pub organization: String,
    /// Kto certifikát vydal, od najbližšieho po koreň.
    pub issuers: Vec<Authority>,
    /// To isté o časovej pečiatke. Podpis bez nej má zoznam prázdny.
    pub stamp_issuers: Vec<Authority>,
}

/// Certifikačná autorita v reťazi podpisu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authority {
    /// Názov.
    pub name: String,
    /// Odtlačok SHA-256 jej verejného kľúča.
    pub key: String,
}

/// Čo o sebe hovorí balík MSI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Kód tejto verzie (`ProductCode`).
    pub code: String,
    /// Kód všetkých verzií (`UpgradeCode`).
    pub upgrade_code: String,
    /// Názov výrobku.
    pub product: String,
    /// Výrobca.
    pub manufacturer: String,
    /// Verzia.
    pub version: String,
    /// Pre aký procesor a jazyk je, napríklad `x64;1033`.
    pub platform: String,
}

/// Súbor, o ktorom sa rozhoduje. Kým sa s ním pracuje, nesmie ho nikto zmeniť.
pub trait Evidence {
    /// Dĺžka súboru.
    fn size(&self) -> Result<u64, String>;

    /// Overí podpis aj s celou reťazou certifikátov. Neplatný alebo chýbajúci podpis je chyba.
    fn signature(&self) -> Result<Signature, String>;

    /// Celý obsah súboru od začiatku.
    fn content(&self) -> Result<Box<dyn Read + '_>, String>;

    /// Prúd `\5DigitalSignature` zloženého súboru. Podpis balíka MSI tento prúd nekryje, preto sa doň
    /// dá dopísať značka s nastaveniami inštalácie bez porušenia podpisu, a to aj v inom sektore než
    /// surové bajty alebo za nulou. Číta sa cez Windows, iba na čítanie, z tej istej držanej kópie.
    fn signature_stream(&self) -> Result<Vec<u8>, String>;

    /// Prečíta údaje z balíka MSI. Volá sa, až keď je jasné, kto ho podpísal.
    fn package(&self) -> Result<Package, String>;
}

impl Processor {
    fn platform(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "Arm64",
        }
    }
}

impl Programs {
    /// Zoznam pre počítač s týmto procesorom.
    pub fn on(mut self, processor: Processor) -> Self {
        for program in &mut self.programs {
            if let Some(latest) = &mut program.latest {
                latest.processor = processor;
                if processor == Processor::Arm64 {
                    program.url.clone_from(&latest.url_arm64);
                }
            }
        }
        self
    }
}

impl Program {
    /// Prípustná dĺžka súboru.
    pub fn sizes(&self) -> RangeInclusive<u64> {
        let [min, max] = (self.latest.as_ref()).map_or([self.size; 2], |latest| latest.sizes);
        min..=max
    }

    /// Verzia, ktorá sa nainštaluje; `None`, kým ju nepovie až overený súbor.
    pub fn exact_version(&self) -> Option<&str> {
        let known = self.latest.is_none() || self.installed.key.is_some();
        known.then_some(&*self.version)
    }

    /// Overí súbor podľa pravidiel namiesto odtlačku. Vráti program tak, akoby bol v zozname práve
    /// v tejto verzii: s jej číslom a kódom balíka.
    pub fn verify(&self, file: &dyn Evidence) -> Result<Self, String> {
        let latest = self.latest.as_ref().ok_or("program má pevný odtlačok")?;
        let size = file.size()?;
        if !self.sizes().contains(&size) {
            return Err(format!("súbor má {size} bajtov, toľko mať nemá"));
        }
        let signature = file.signature()?;
        let signer = self.signer.as_deref().unwrap_or_default();
        if signature.name != signer || signature.organization != signer {
            return Err(format!(
                "súbor podpísal niekto iný: {}, nie {signer}",
                signature.name
            ));
        }
        let known = |chain: &[Authority]| chain.iter().any(|one| one.key == latest.authority);
        if !known(&signature.issuers) {
            return Err(format!(
                "súbor má podpis s menom {signer}, ale nevydala ho certifikačná autorita, ktorú ZORA \
                 pozná"
            ));
        }
        if !known(&signature.stamp_issuers) {
            return Err("súbor má podpis bez časovej pečiatky, ktorú ZORA pozná".to_owned());
        }
        let added = || {
            format!("súbor podpísal {signer}, ale niekto doň pridal vlastné nastavenia inštalácie")
        };
        // Bez kontroly neznámej podoby by sa pridané nastavenia nedali spoznať.
        let unknown = || {
            "súbor si číta nastavenia inštalácie inak, než ZORA pozná; skús novšiu ZORU".to_owned()
        };
        // Najprv surovo celý súbor: značka s nastaveniami kdekoľvek v jeho bajtoch.
        match read_marks(&mut *file.content()?).map_err(|error| format!("súbor: {error}"))? {
            Marks::Empty => {}
            Marks::Filled => return Err(added()),
            Marks::Unknown => return Err(unknown()),
        }
        // Potom prúd podpisu, ktorý podpis nekryje. Značku v ňom čítame podľa dvoch bajtov dĺžky a celú,
        // aj za nulou: tam ju surové prezretie nevidí a nemusí ani ležať súvisle s okolím.
        match marks_in_signature(&file.signature_stream()?) {
            Marks::Empty => {}
            Marks::Filled => return Err(added()),
            Marks::Unknown => return Err(unknown()),
        }
        let package = file.package()?;
        let same = |found: &str, wanted: &str| found.eq_ignore_ascii_case(wanted);
        let family = self.installed.upgrade_code.as_deref().unwrap_or_default();
        if package.product != latest.product
            || package.manufacturer != latest.manufacturer
            || !same(&package.upgrade_code, family)
        {
            return Err(format!(
                "súbor podpísal {signer}, ale nie je to {}: je v ňom {}",
                self.name, package.product
            ));
        }
        let platform = package.platform.split(';').next().unwrap_or_default();
        if !same(platform, latest.processor.platform()) {
            return Err("súbor je pre iný druh procesora".to_owned());
        }
        let versions = numbers(&package.version).zip(numbers(&self.version));
        let order = versions.map(|(found, least)| found.cmp(&least));
        if package.version.len() >= 32 || order.is_none_or(Ordering::is_lt) {
            return Err(format!(
                "súbor má verziu {}, ZORA prijme najmenej {}; staršia môže mať známe chyby",
                package.version, self.version
            ));
        }
        if package_code(&package.code).is_none() {
            return Err("súbor nemá platný kód balíka".to_owned());
        }
        let mut exact = self.clone();
        exact.version = package.version;
        exact.installed.key = Some(package.code);
        Ok(exact)
    }
}

/// Čo je v súbore za značkami [`MARK`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// Značka v ňom nie je vôbec, ani v kóde inštalátora, ktorý ju má hľadať.
    Unknown,
    /// Za žiadnou nie sú nastavenia.
    Empty,
    /// Niekde sú.
    Filled,
}

/// Prezrie celý súbor, nech je značka kdekoľvek.
fn read_marks(content: &mut dyn Read) -> io::Result<Marks> {
    let mut marks = Marks::Unknown;
    let mut seen = Vec::new();
    loop {
        let read = (&mut *content).take(CHUNK as u64).read_to_end(&mut seen)?;
        // Značka blízko konca prečítanej časti môže pokračovať v ďalšej.
        let done = if read == 0 {
            seen.len()
        } else {
            seen.len().saturating_sub(MARK_REACH)
        };
        let mut at = 0;
        while let Some(next) = seen[at..done].iter().position(|byte| *byte == MARK[0]) {
            at += next;
            if let Some(after) = seen[at..].strip_prefix(MARK) {
                // Text sa končí prvou nulou. Bez rovnítka je to iba kód inštalátora, ktorý značku hľadá.
                let mut text = after
                    .iter()
                    .skip(2)
                    .take(0xFFFF)
                    .take_while(|byte| **byte != 0);
                if text.any(|byte| *byte == b'=') {
                    return Ok(Marks::Filled);
                }
                marks = Marks::Empty;
            }
            at += 1;
        }
        if read == 0 {
            return Ok(marks);
        }
        seen.drain(..done);
    }
}

/// Čo je v prúde podpisu za značkami. Na rozdiel od surového prezretia prečíta dĺžku z dvoch bajtov
/// (poradie od najvyššieho) a prezrie celú hodnotu, aj to, čo je za prvou nulou. Pravý súbor má za
/// značkou dĺžku nula; čokoľvek s nastavením (znakom `=`) sa odmietne.
fn marks_in_signature(stream: &[u8]) -> Marks {
    let mut marks = Marks::Unknown;
    let mut at = 0;
    while let Some(next) = stream[at..].iter().position(|byte| *byte == MARK[0]) {
        at += next;
        if let Some([high, low, value @ ..]) = stream[at..].strip_prefix(MARK) {
            let length = usize::from(u16::from_be_bytes([*high, *low]));
            let value = value.get(..length).unwrap_or(value);
            if value.contains(&b'=') {
                return Marks::Filled;
            }
            marks = Marks::Empty;
        }
        at += 1;
    }
    marks
}

/// Overí v zozname výnimku samu: kto ju má a či sa zhoduje s tým, čo je tu v kóde.
pub(super) fn check(program: &Program, latest: &Latest, require: &mut dyn FnMut(bool, &str)) {
    let server = program.address().map_or("", |(server, _)| server);
    let signer = program.signer.as_deref().unwrap_or_default();
    let family = program.installed.upgrade_code.as_deref();
    require(
        [
            &program.id,
            server,
            signer,
            &latest.authority,
            family.unwrap_or_default(),
        ] == ONLY,
        "pravidlá namiesto odtlačku smie mať iba program, ktorý určuje kód v latest.rs, a iba \
         s jeho serverom, podpisom, autoritou a kódom balíka",
    );
    let arm = latest.url_arm64.strip_prefix("https://");
    let arm = arm.and_then(|rest| rest.split_once('/'));
    require(
        arm.is_some_and(|(other, _)| other == server) && latest.url_arm64 != program.url,
        "súbor pre ARM má byť na tom istom serveri, ale na inej adrese",
    );
    let [min, max] = latest.sizes;
    require(
        min > 0 && min < max && (min..=max).contains(&program.size),
        "rozsah dĺžky súboru má obsahovať tú bežnú",
    );
    require(
        program.kind == Kind::Msi && program.updates_itself,
        "bez odtlačku smie byť iba balík MSI programu, ktorý sa aktualizuje sám",
    );
    require(
        program.installed.key.is_none(),
        "kód balíka sa vopred nepozná, do zoznamu nepatrí",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(content: &[u8]) -> Option<Marks> {
        read_marks(&mut &*content).ok()
    }

    #[test]
    fn added_settings_are_found_anywhere() {
        let tag = b"Gact2.0Omaha\0\x09brand=ABC";
        // Takto vyzerá značka v kóde inštalátora a prázdna značka v ňom.
        let code = b"Gact2.0Omaha\0.\0p\0k\0g\0\0\0a=b";
        let empty = b"Gact2.0Omaha\0\0\0\0a=b";
        assert_eq!(marks(b""), Some(Marks::Unknown));
        assert_eq!(marks(b"brand=ABC Gact2.0Omah"), Some(Marks::Unknown));
        assert_eq!(marks(b"GGact2.0Omaha"), Some(Marks::Empty));
        assert_eq!(marks(&[&code[..], empty].concat()), Some(Marks::Empty));
        for (length, places) in [
            (
                2 * CHUNK + 100,
                vec![0, 1, CHUNK - 20, CHUNK - 5, CHUNK, 2 * CHUNK],
            ),
            (
                CHUNK,
                vec![
                    CHUNK - MARK_REACH - 1,
                    CHUNK - MARK_REACH,
                    CHUNK - tag.len(),
                ],
            ),
            (tag.len(), vec![0]),
        ] {
            for place in places {
                let mut content = vec![0; length];
                content[place..][..tag.len()].copy_from_slice(tag);
                assert_eq!(marks(&content), Some(Marks::Filled), "{length} {place}");
                // Skorší kód inštalátora ju nezakryje.
                let both = [&code[..], empty, &content].concat();
                assert_eq!(marks(&both), Some(Marks::Filled), "{length} {place}");
            }
        }
        // Dlhý text, ktorého rovnítko je až v ďalšej časti.
        let mut content = vec![b'x'; CHUNK + 60_000];
        content[CHUNK - 100..][..MARK.len()].copy_from_slice(MARK);
        assert_eq!(marks(&content), Some(Marks::Empty));
        content[CHUNK + 50_000] = b'=';
        assert_eq!(marks(&content), Some(Marks::Filled));
    }

    /// Značka s dvoma bajtmi dĺžky hodnoty (poradie od najvyššieho) a hodnotou. Dĺžky v skúške sú malé.
    fn with_length(value: &[u8]) -> Vec<u8> {
        let length = [(value.len() >> 8) as u8, value.len() as u8];
        [b"podpis", MARK, &length, value, b"zvysok"].concat()
    }

    #[test]
    fn signature_stream_reads_the_whole_declared_length() {
        // Pravá podoba: za značkou je dĺžka nula.
        assert_eq!(marks_in_signature(&with_length(b"")), Marks::Empty);
        assert_eq!(marks_in_signature(b"iba podpis bez znacky"), Marks::Unknown);
        // Nastavenie schované za nulou. Surové prezretie by sa pri nule zastavilo a nič by nenašlo.
        let hidden = with_length(b"\0&etoken=cudzia-sprava");
        assert_eq!(marks(&hidden), Some(Marks::Empty));
        assert_eq!(marks_in_signature(&hidden), Marks::Filled);
        // Za dvoma bajtmi dĺžky sa `=` nehľadá, iba v hodnote s touto dĺžkou.
        assert_eq!(
            marks_in_signature(&with_length(b"brand=ABC")),
            Marks::Filled
        );
        // Dĺžka kratšia než nastavenie ho zakryť nedá: číta sa celá uvedená dĺžka.
        let mut short = [MARK, &[0, 2], b"xx=y"].concat();
        assert_eq!(marks_in_signature(&short), Marks::Empty);
        short[MARK.len() + 1] = 4;
        assert_eq!(marks_in_signature(&short), Marks::Filled);
    }
}
