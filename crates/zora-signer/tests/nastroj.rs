//! Nástroj vlastníka na napodobnenom počítači: čo vznikne, čo sa nikdy neprepíše a čo sa nepodpíše.
//! Skutočné šifrovanie a skripty skúša `windows.rs`.

use std::cell::{Cell, RefCell};
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};

use zora_core::secret::Secret;
use zora_core::signed::Keys;
use zora_sign::hmac::Hmac;
use zora_sign::sha2::{Sha256, Sha384};
use zora_sign::{Odtlacok, dvojpodpis, p384};
use zora_signer::keys::{Key, Kind, all, find, store};
use zora_signer::{Hidden, System, backup, sign};

/// Počítač s vlastným kľúčom namiesto ochrany Windows. Šifra je iba na skúšku.
struct Toy {
    own: [u8; 8],
    passwords: RefCell<Vec<&'static str>>,
    same_disk: Cell<bool>,
    /// Súbor sa zapíše iba spolovice.
    broken_disk: Cell<bool>,
    /// Priečinok, v ktorom počas skúšobného otvorenia ešte nesmie byť nič s názvom zálohy.
    watched: RefCell<Option<PathBuf>>,
}

impl Toy {
    fn new() -> Self {
        Self {
            own: RandomState::new().hash_one(0).to_le_bytes(),
            passwords: RefCell::default(),
            same_disk: Cell::new(false),
            broken_disk: Cell::new(false),
            watched: RefCell::default(),
        }
    }

    /// Čo človek postupne napíše.
    fn types(&self, passwords: &[&'static str]) {
        *self.passwords.borrow_mut() = passwords.iter().rev().copied().collect();
    }
}

fn mix(key: &[u8], nonce: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mixed = Vec::new();
    for (index, part) in data.chunks(32).enumerate() {
        let stream = Hmac::<Sha256>::z(key, &[nonce, &index.to_le_bytes()[..]].concat());
        mixed.extend(part.iter().zip(stream).map(|(a, b)| a ^ b));
    }
    mixed
}

fn tag(key: &[u8], nonce: &[u8], head: &[u8], sealed: &[u8]) -> Vec<u8> {
    Hmac::<Sha256>::z(key, &[nonce, head, b"|", sealed].concat())[..16].to_vec()
}

impl System for Toy {
    fn random(&self, bytes: &mut [u8]) -> Result<(), String> {
        let random = RandomState::new();
        for (index, part) in bytes.chunks_mut(8).enumerate() {
            part.copy_from_slice(&random.hash_one(index).to_le_bytes()[..part.len()]);
        }
        Ok(())
    }

    fn protect(&self, data: &Hidden) -> Result<Vec<u8>, String> {
        let own = Hidden::new(self.own.to_vec());
        self.seal(&own, &[1; 12], b"", data)
    }

    fn unprotect(&self, data: &[u8]) -> Result<Hidden, String> {
        let own = Hidden::new(self.own.to_vec());
        self.unseal(&own, &[1; 12], b"", data)
    }

    fn derive(&self, password: &Hidden, salt: &[u8], rounds: u32) -> Result<Hidden, String> {
        let what = [salt, &rounds.to_le_bytes()].concat();
        Ok(Hidden::new(Hmac::<Sha256>::z(password.bytes(), &what)))
    }

    fn seal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        data: &Hidden,
    ) -> Result<Vec<u8>, String> {
        let mut sealed = mix(key.bytes(), nonce, data.bytes());
        sealed.extend(tag(key.bytes(), nonce, head, &sealed));
        Ok(sealed)
    }

    fn unseal(
        &self,
        key: &Hidden,
        nonce: &[u8; 12],
        head: &[u8],
        sealed: &[u8],
    ) -> Result<Hidden, String> {
        if let Some(folder) = &*self.watched.borrow() {
            let files = fs::read_dir(folder).unwrap();
            let names: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
            assert_eq!(names, ["zora-kluce.rozrobene"]);
        }
        let (sealed, end) = sealed.split_last_chunk::<16>().ok_or("krátke")?;
        if tag(key.bytes(), nonce, head, sealed) != end {
            return Err("značka nesedí".to_owned());
        }
        Ok(Hidden::new(mix(key.bytes(), nonce, sealed)))
    }

    fn create_private(&self, path: &Path, content: &[u8]) -> Result<(), String> {
        let mut file = fs::File::create_new(path).map_err(|error| error.to_string())?;
        let size = if self.broken_disk.get() {
            content.len() / 2
        } else {
            content.len()
        };
        file.write_all(&content[..size]).unwrap();
        Ok(())
    }

    fn same_disk(&self, _: &Path, _: &Path) -> Result<bool, String> {
        Ok(self.same_disk.get())
    }

    fn password(&self, _: &str) -> Result<Secret, String> {
        let password = self.passwords.borrow_mut().pop().ok_or("niet hesla")?;
        Ok(Secret::new(password)?)
    }
}

/// Priečinok, ktorý sa po skúške zmaže.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-podpis-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn files(&self) -> Vec<(String, Vec<u8>)> {
        let files = fs::read_dir(&self.0).unwrap().map(|file| file.unwrap());
        let mut files: Vec<_> = files
            .map(|file| {
                let name = file.file_name().into_string().unwrap();
                (name, fs::read(file.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn new_key(system: &Toy, folder: &Folder, kind: Kind) -> Key {
    let key = Key::new(system, kind).unwrap();
    store(system, &folder.0, &key).unwrap();
    key
}

#[track_caller]
fn refused<T>(result: Result<T, String>, word: &str) {
    let error = result.err().expect("malo to byť odmietnuté");
    assert!(error.contains(word), "{error}");
}

const GOOD: &str = "dlhé heslo zálohy";

#[test]
fn stored_key_is_found_and_never_overwritten() {
    let (system, folder) = (Toy::new(), Folder::new("kluce"));
    for (kind, length) in [(Kind::P384, 194), (Kind::Slhdsa, 64)] {
        let key = new_key(&system, &folder, kind);
        assert_eq!(key.public().len(), length);
        let found = find(&system, &folder.0, kind, key.public()).unwrap();
        assert_eq!(found.public(), key.public());
        // To isté ešte raz nič nezmení.
        let before = folder.files();
        store(&system, &folder.0, &key).unwrap();
        assert_eq!(folder.files(), before);
        // Druhý kľúč dostane vlastný súbor.
        new_key(&system, &folder, kind);
        assert_eq!(folder.files().len(), before.len() + 1);
        // Kľúč, ktorý tento počítač neotvorí, ostane, ako bol.
        let other = Toy::new();
        refused(store(&other, &folder.0, &key), "Súbor premenuj");
        refused(find(&other, &folder.0, kind, key.public()), "inému kontu");
        assert_eq!(folder.files().len(), before.len() + 1);
    }
    assert_eq!(all(&system, &folder.0).unwrap().len(), 4);
    let unknown = find(&system, &folder.0, Kind::Slhdsa, &"ab".repeat(32));
    refused(unknown, "obnova-klucov.ps1");
}

#[test]
fn key_of_another_name_is_not_believed() {
    let (system, folder) = (Toy::new(), Folder::new("vymena"));
    let one = new_key(&system, &folder, Kind::Slhdsa);
    let [(name, content)] = &folder.files()[..] else {
        panic!("jeden súbor");
    };
    // Súbor s rovnakým koncom názvu, v ktorom je iný kľúč.
    let end = &one.public()[48..];
    let claimed = format!("{}{end}", "0".repeat(48));
    refused(find(&system, &folder.0, Kind::Slhdsa, &claimed), "iný kľúč");
    // Skrátený a zmenený súbor.
    for bad in [
        &content[..content.len() - 1],
        &[&content[..], b"x"].concat(),
    ] {
        fs::write(folder.0.join(name), bad).unwrap();
        refused(
            find(&system, &folder.0, Kind::Slhdsa, one.public()),
            "nedá otvoriť",
        );
        // Jediný nečitateľný kľúč zastaví aj zálohu.
        refused(all(&system, &folder.0).map(|_| ()), name);
    }
}

#[test]
fn half_written_key_does_not_stay() {
    let (system, folder) = (Toy::new(), Folder::new("disk"));
    let key = Key::new(&system, Kind::Slhdsa).unwrap();
    system.broken_disk.set(true);
    refused(store(&system, &folder.0, &key), "nedá otvoriť");
    assert!(folder.files().is_empty());
}

#[test]
fn repository_is_no_place_for_keys() {
    let (system, folder) = (Toy::new(), Folder::new("repozitar"));
    let keys = Folder::new("repozitar-kluce");
    fs::create_dir(folder.0.join(".git")).unwrap();
    let key = new_key(&system, &keys, Kind::Slhdsa);
    for inside in [folder.0.clone(), folder.0.join("hlboko/vnutri")] {
        refused(store(&system, &inside, &key), "s repozitárom");
        system.types(&[GOOD, GOOD]);
        refused(backup::create(&system, &keys.0, &inside), "s repozitárom");
        assert!(fs::read_dir(&inside).unwrap().all(|file| {
            let name = file.unwrap().file_name();
            name == ".git" || name == "hlboko"
        }));
    }
}

#[test]
fn backup_returns_the_same_keys_on_another_computer() {
    let (system, folder) = (Toy::new(), Folder::new("zaloha"));
    let usb = Folder::new("zaloha-usb");
    let second = new_key(&system, &folder, Kind::Slhdsa);
    let first = new_key(&system, &folder, Kind::P384);
    system.types(&[GOOD, GOOD]);
    let (path, count) = backup::create(&system, &folder.0, &usb.0).unwrap();
    assert_eq!((count, usb.files().len()), (2, 1));
    // Druhá záloha prvú neprepíše.
    system.types(&[GOOD, GOOD]);
    let (next, _) = backup::create(&system, &folder.0, &usb.0).unwrap();
    assert!(next != path && next.ends_with("zora-kluce-2.zaloha"));
    assert_ne!(fs::read(&next).unwrap(), fs::read(&path).unwrap());

    let (other, empty) = (Toy::new(), Folder::new("zaloha-novy"));
    other.types(&["zlé heslo, ale dlhé"]);
    refused(
        backup::restore(&other, &path, &empty.0),
        "rozloženie klávesnice",
    );
    assert!(empty.files().is_empty());
    other.types(&[GOOD]);
    let restored = backup::restore(&other, &path, &empty.0).unwrap();
    assert_eq!(restored.len(), 2);
    for key in [&first, &second] {
        find(&other, &empty.0, key.kind(), key.public()).unwrap();
    }
    // Obnova do priečinka, kde už kľúče sú, nič nezmení.
    let before = empty.files();
    other.types(&[GOOD]);
    backup::restore(&other, &path, &empty.0).unwrap();
    assert_eq!(empty.files(), before);
}

/// Kto zastaví nástroj uprostred, nenájde na USB kľúči súbor, ktorý zálohu iba predstiera.
#[test]
fn backup_gets_its_name_only_after_it_was_opened() {
    let (system, folder) = (Toy::new(), Folder::new("nazov"));
    let usb = Folder::new("nazov-usb");
    new_key(&system, &folder, Kind::Slhdsa);
    // Zvyšok po takom zastavení ďalšej zálohe neprekáža.
    fs::write(usb.0.join("zora-kluce.rozrobene"), "polovica").unwrap();
    system.types(&[GOOD, GOOD]);
    *system.watched.borrow_mut() = Some(usb.0.clone());
    backup::create(&system, &folder.0, &usb.0).unwrap();
    let names: Vec<_> = usb.files().into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["zora-kluce-1.zaloha"]);
}

#[test]
fn bad_backup_never_appears() {
    let (system, folder) = (Toy::new(), Folder::new("zla-zaloha"));
    let usb = Folder::new("zla-zaloha-usb");
    let create = || backup::create(&system, &folder.0, &usb.0);
    refused(create(), "nie je žiadny kľúč");
    new_key(&system, &folder, Kind::Slhdsa);
    for (passwords, reason) in [
        (["jedenásť zn", "jedenásť zn"], "aspoň 12"),
        (["", ""], "aspoň 12"),
        ([GOOD, "dlhé heslo zalohy"], "nezhodujú"),
    ] {
        system.types(&passwords);
        refused(create(), reason);
    }
    system.types(&[GOOD, GOOD]);
    system.same_disk.set(true);
    refused(create(), "to isté písmeno disku");
    assert!(usb.files().is_empty());
}

#[test]
fn changed_backup_is_refused() {
    let (system, folder) = (Toy::new(), Folder::new("zmena"));
    let (usb, empty) = (Folder::new("zmena-usb"), Folder::new("zmena-novy"));
    new_key(&system, &folder, Kind::Slhdsa);
    system.types(&[GOOD, GOOD]);
    let (path, _) = backup::create(&system, &folder.0, &usb.0).unwrap();
    let good = fs::read_to_string(&path).unwrap();
    assert_eq!(good.lines().count(), 7);
    let lines: Vec<&str> = good.lines().collect();
    let mut bad = vec![
        good.replace("kroky=1000000", "kroky=1000001"),
        good.replace("kroky=1000000", "kroky=599999"),
        good.replace("kroky=1000000", "kroky=4000000000"),
        good.replace("kroky=1000000", "kroky=01000000"),
        good.replace("zora-zaloha-1", "zora-zaloha-2"),
        good.replace('\n', "\r\n"),
        format!("{good}\n"),
        good.trim_end().to_owned(),
        String::new(),
    ];
    for (index, line) in lines.iter().enumerate() {
        bad.push(good.replacen(&format!("{line}\n"), "", 1));
        // Posledná číslica soli, jednorazového čísla a údajov.
        if [3, 5, 6].contains(&index) {
            let last = if line.ends_with('0') { '1' } else { '0' };
            let changed = format!("{}{last}", &line[..line.len() - 1]);
            bad.push(good.replacen(line, &changed, 1));
        }
    }
    for bad in bad {
        fs::write(&path, &bad).unwrap();
        system.types(&[GOOD]);
        assert!(backup::restore(&system, &path, &empty.0).is_err(), "{bad}");
    }
    assert!(empty.files().is_empty());
}

/// Zoznam vydania, aký pripraví skript.
const LIST: &str = r#"{
  "format": 1,
  "druh": "zora-vydanie",
  "vydane": "2027-01-01",
  "verzia": "1.2.3",
  "subory": [
    { "nazov": "Zora.exe", "architektura": "x64", "velkost": 5, "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" }
  ]
}
"#;

#[test]
fn signature_is_made_only_when_zora_would_accept_it() {
    let (system, folder) = (Toy::new(), Folder::new("podpis"));
    let second = new_key(&system, &folder, Kind::Slhdsa);
    let in_file = new_key(&system, &folder, Kind::P384);
    // Druhý kľúč je v zariadení, nástroj o ňom vie iba verejnú časť.
    let device = p384::tajny_kluc(&[9; 56]);
    let device_public: String = p384::verejny_kluc(&device)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let keys = Keys::parse(&format!(
        "hlavny-p384: {device_public}\nhlavny-slhdsa: {shared}\nzalozny-p384: {}\nzalozny-slhdsa: {shared}\n",
        in_file.public(),
        shared = second.public(),
    ))
    .unwrap();
    // Takto podpisuje Windows: odtlačok účelu, konca riadka a zoznamu.
    let by_device = |context: &str, list: &str| {
        let digest = Sha384::z(format!("{context}\n{list}").as_bytes());
        let signature = p384::podpis_ecdsa(&device, &digest.try_into().unwrap()).unwrap();
        signature
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let sign = |name: &str, list: &str, hardware: Option<&str>| {
        sign::sign(&system, &keys, name, &folder.0, list.as_bytes(), hardware)
    };
    let good = by_device("ZORA vydanie v1", LIST);
    let main = sign("hlavny", LIST, Some(&good)).unwrap();
    let backup = sign("zalozny", LIST, None).unwrap();
    for (signature, name) in [(&main, "hlavny"), (&backup, "zalozny")] {
        assert_eq!(signature.len(), dvojpodpis::TEXT_B);
        let verified = sign::verify(&keys, LIST.as_bytes(), signature.as_bytes());
        assert_eq!(verified, Ok(name));
    }
    refused(
        sign::verify(&keys, b"{}", main.as_bytes()),
        "podpis nie je platný",
    );

    // Podpis iného zariadenia, na iný účel, iného zoznamu a v inom tvare.
    let other = by_device("ZORA programy v1", LIST);
    let changed = by_device("ZORA vydanie v1", &LIST.replace("1.2.3", "1.2.4"));
    for hardware in [&other, &changed] {
        refused(sign("hlavny", LIST, Some(hardware)), "P-384 nepatrí");
    }
    refused(sign("zalozny", LIST, Some(&good)), "P-384 nepatrí");
    for bad in ["", &good[2..], &good.to_uppercase(), &format!("{good}00")] {
        refused(sign("hlavny", LIST, Some(bad)), "192");
    }
    // Kľúč zo zariadenia v súbore nie je a tretia dvojica neexistuje.
    refused(sign("hlavny", LIST, None), "chýba");
    refused(sign("treti", LIST, None), "treti");
    // Podpísať sa nedá nič iné než zoznam vydania.
    let programs = LIST.replace("zora-vydanie", "zora-programy");
    refused(sign("zalozny", &programs, None), "neprijala");
    refused(sign("zalozny", "ahoj", None), "neprijala");
}
