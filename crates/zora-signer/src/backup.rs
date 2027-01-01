//! Záloha všetkých kľúčov na inom disku, chránená heslom.
//!
//! Je to obyčajný text, aby sa dala otvoriť aj bez tohto programu:
//!
//! ```text
//! format=zora-zaloha-1
//! odvodenie=pbkdf2-hmac-sha-256
//! kroky=1000000
//! sol=<32 bajtov>
//! sifra=aes-256-gcm
//! cislo=<12 bajtov>
//! data=<zašifrované kľúče a 16 bajtov značky>
//! ```
//!
//! Bajty sú malými šestnástkovými číslicami, každý riadok končí znakom 0x0A. Kľúč šifry vznikne z hesla
//! v UTF-8. Riadky pred `data=` nie sú zašifrované, značka však prezradí aj ich zmenu. Zašifrované sú
//! kľúče za sebou: bajt 1 a 48 bajtov kľúča P-384, alebo bajt 2 a 64 bajtov kľúča SLH-DSA.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use zora_core::secret::Secret;
use zora_sign::rovnake;

use crate::keys::{self, Key, all, from_hex, hex, join, split, store};
use crate::{Hidden, System, outside_repository};

/// Najkratšie heslo v znakoch.
pub const MIN_PASSWORD: usize = 12;

/// Koľkokrát sa heslo pri odvodení kľúča prepočíta. Na bežnom počítači to trvá okolo sekundy.
const ROUNDS: u32 = 1_000_000;

/// Slabšiu zálohu nástroj nikdy nevytvoril a pri vyššom čísle by čakal celé hodiny.
const ACCEPTED_ROUNDS: std::ops::RangeInclusive<u32> = 600_000..=20_000_000;

/// Zazálohuje všetky kľúče z priečinka do nového súboru, prečíta ho späť a skúšobne otvorí. Vráti súbor
/// a počet kľúčov.
pub fn create(
    system: &dyn System,
    folder: &Path,
    target: &Path,
) -> Result<(PathBuf, usize), String> {
    let keys = all(system, folder)?;
    if keys.is_empty() {
        return Err(format!(
            "v priečinku {} nie je žiadny kľúč",
            folder.display()
        ));
    }
    outside_repository(target)?;
    if system.same_disk(folder, target)? {
        return Err(format!(
            "{} má to isté písmeno disku ako kľúče. Keby sa disk pokazil, prídeš o oboje; vyber USB kľúč",
            target.display()
        ));
    }
    let password = new_password(system)?;
    let text = write(system, &keys, &password)?;
    let path = free_name(target)?;
    // Názov zálohy dostane až súbor, ktorý sa skúšobne otvoril. Zvyšok po prerušení sa prepíše.
    let part = target.join("zora-kluce.rozrobene");
    let shown = |error: String| format!("{}: {error}", part.display());
    let written = File::create(&part).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let checked = written
        .map_err(|error| shown(error.to_string()))
        .and_then(|()| open(system, &part, &password))
        .and_then(|found| {
            let same = rovnake(join(&found).bytes(), join(&keys).bytes());
            let different = || shown("po zápise sa prečítala inak".to_owned());
            same.then_some(()).ok_or_else(different)
        })
        .and_then(|()| fs::rename(&part, &path).map_err(|error| shown(error.to_string())));
    if let Err(error) = checked {
        let _ = fs::remove_file(&part);
        return Err(format!("{error}. Záloha nevznikla"));
    }
    Ok((path, keys.len()))
}

/// Obnoví kľúče zo zálohy. Čo už v priečinku je, ostane. Vráti verejné kľúče aj s druhom.
pub fn restore(
    system: &dyn System,
    backup: &Path,
    folder: &Path,
) -> Result<Vec<(keys::Kind, String)>, String> {
    let password = system.password("Heslo zálohy: ")?;
    let keys = open(system, backup, &utf8(&password))?;
    let mut restored = Vec::new();
    for key in &keys {
        store(system, folder, key)?;
        restored.push((key.kind(), key.public().to_owned()));
    }
    Ok(restored)
}

fn new_password(system: &dyn System) -> Result<Hidden, String> {
    let question = format!("Nové heslo zálohy, aspoň {MIN_PASSWORD} znakov: ");
    let first = system.password(&question)?;
    // Posledná je ukončovacia nula.
    if char::decode_utf16(first.units().iter().copied()).count() <= MIN_PASSWORD {
        return Err(format!("heslo musí mať aspoň {MIN_PASSWORD} znakov"));
    }
    let second = system.password("To isté heslo ešte raz: ")?;
    if first.units() != second.units() {
        return Err("heslá sa nezhodujú, skús to znova".to_owned());
    }
    Ok(utf8(&first))
}

fn utf8(password: &Secret) -> Hidden {
    let units = password.units();
    let units = units.strip_suffix(&[0]).unwrap_or(units);
    // Miesto sa vyhradí naraz. Zväčšovanie by v pamäti nechalo neprepísané kópie.
    let mut text = String::with_capacity(3 * units.len());
    text.extend(char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{fffd}')));
    Hidden::new(text.into_bytes())
}

/// Najbližšie voľné číslo; najnovšia záloha má najvyššie.
fn free_name(folder: &Path) -> Result<PathBuf, String> {
    (1..1000)
        .map(|number| folder.join(format!("zora-kluce-{number}.zaloha")))
        .find(|path| fs::symlink_metadata(path).is_err())
        .ok_or_else(|| format!("{}: záloh je priveľa", folder.display()))
}

fn write(system: &dyn System, keys: &[Key], password: &Hidden) -> Result<String, String> {
    let (mut salt, mut nonce) = ([0; 32], [0; 12]);
    system.random(&mut salt)?;
    system.random(&mut nonce)?;
    let head = head(ROUNDS, &salt, &nonce);
    let key = system.derive(password, &salt, ROUNDS)?;
    let sealed = system.seal(&key, &nonce, head.as_bytes(), &join(keys))?;
    Ok(format!("{head}data={}\n", hex(&sealed)))
}

fn head(rounds: u32, salt: &[u8], nonce: &[u8]) -> String {
    format!(
        "format=zora-zaloha-1\nodvodenie=pbkdf2-hmac-sha-256\nkroky={rounds}\nsol={}\n\
         sifra=aes-256-gcm\ncislo={}\n",
        hex(salt),
        hex(nonce)
    )
}

fn open(system: &dyn System, path: &Path, password: &Hidden) -> Result<Vec<Key>, String> {
    let shown = |error: &str| format!("{}: {error}", path.display());
    let text = fs::read(path).map_err(|error| shown(&error.to_string()))?;
    let text = String::from_utf8(text).map_err(|_| shown("nie je to záloha kľúčov ZORY"))?;
    let Parsed {
        rounds,
        salt,
        nonce,
        data,
    } = parse(&text).ok_or_else(|| shown("nie je to záloha kľúčov ZORY alebo je neúplná"))?;
    if !ACCEPTED_ROUNDS.contains(&rounds) {
        return Err(shown("počet krokov je mimo povolených hraníc"));
    }
    let key = system.derive(password, &salt, rounds)?;
    let head = head(rounds, &salt, &nonce);
    let bytes = system
        .unseal(&key, &nonce, head.as_bytes(), &data)
        .map_err(|_| shown("heslo nie je správne alebo je záloha poškodená. Skontroluj rozloženie klávesnice, napríklad y a z"))?;
    let keys = split(&bytes).filter(|keys| !keys.is_empty());
    keys.ok_or_else(|| shown("v zálohe nie sú platné kľúče"))
}

/// Záloha pred otvorením.
struct Parsed {
    rounds: u32,
    salt: Vec<u8>,
    nonce: [u8; 12],
    data: Vec<u8>,
}

/// Prijme iba presne taký zápis, aký vytvára [`write`].
fn parse(text: &str) -> Option<Parsed> {
    let mut lines = text.split('\n');
    let mut value = |name| lines.next()?.strip_prefix(name);
    value("format=zora-zaloha-1")?;
    value("odvodenie=pbkdf2-hmac-sha-256")?;
    let rounds = value("kroky=")?.parse().ok()?;
    let salt = from_hex(value("sol=")?)?;
    value("sifra=aes-256-gcm")?;
    let nonce: [u8; 12] = from_hex(value("cislo=")?)?.try_into().ok()?;
    let data = from_hex(value("data=")?)?;
    let same = format!("{}data={}\n", head(rounds, &salt, &nonce), hex(&data)) == text;
    (same && salt.len() == 32).then_some(Parsed {
        rounds,
        salt,
        nonce,
        data,
    })
}
