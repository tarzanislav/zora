//! Nová verzia na napodobnenej sieti: kedy sa ZORA pripojí, čomu uverí a čo ostane na disku.

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;

use zora_core::programs::Day;
use zora_core::release::{Architecture, Version};
use zora_core::signed::Keys;
use zora_update::{Answer, Memory, Updater, address};

#[path = "parts/net.rs"]
mod net;

use net::signer::{Signer, keys_file, pair};
use net::{Net, PROGRAM, list};

const TODAY: Day = Day(20_810);
const TOMORROW: Day = Day(20_811);
/// Priečinok, ktorý sa po skúške zmaže.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-novinka-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn names(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        names.collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// ZORA 0.1.0 a stránka jej vydaní.
struct Bench {
    net: Net,
    signer: &'static Signer,
    keys: Keys,
    data: Folder,
    beside: Folder,
    downloads: Folder,
}

impl Bench {
    fn new(name: &str) -> Self {
        let (signer, backup) = pair();
        let keys = keys_file(signer.public(), backup.public());
        Self {
            net: Net::default(),
            signer,
            keys: Keys::parse(&keys).unwrap(),
            data: Folder::new(&format!("{name}-konto")),
            beside: Folder::new(&format!("{name}-program")),
            downloads: Folder::new(&format!("{name}-stiahnute")),
        }
    }

    fn updater(&self) -> Updater<'_> {
        Updater {
            world: &self.net,
            keys: &self.keys,
            running: Version([0, 1, 0]),
            architecture: Architecture::X64,
            data: &self.data.0,
        }
    }

    fn release(&self, version: &str) {
        self.net.release(self.signer, version);
    }

    /// Koľkokrát sa ZORA od poslednej otázky pripojila.
    fn asked(&self) -> usize {
        self.net.asked.take().len()
    }

    fn look(&self, day: Day) -> Result<Answer, String> {
        self.updater().look(day, &|| true)
    }

    fn look_now(&self) -> Result<Answer, String> {
        self.updater().look_now(TODAY, &|| true)
    }

    fn fetch(&self) -> Result<PathBuf, String> {
        let folders = [self.beside.0.clone(), self.downloads.0.clone()];
        self.updater().fetch(TODAY, &folders, &|| true)
    }

    fn memory(&self) -> Memory {
        Memory::read(&self.data.0)
    }

    fn change(&self, act: impl FnOnce(&mut Memory)) {
        Memory::change(&self.data.0, act).unwrap();
    }
}

fn new(version: [u32; 3]) -> Result<Answer, String> {
    Ok(Answer::New(Version(version)))
}

const NOTHING: Result<Answer, String> = Ok(Answer::Nothing);

#[test]
fn address_is_fixed() {
    let github = Some(("github.com", "/tarzanislav/zora/releases"));
    assert_eq!(address(), github);
}

#[test]
fn without_keys_zora_never_connects() {
    let mut bench = Bench::new("kluce");
    bench.release("0.2.0");
    let empty = || (String::new(), String::new());
    bench.keys = Keys::parse(&keys_file(empty(), empty())).unwrap();
    assert_eq!(bench.look(TODAY), NOTHING);
    assert!(bench.look_now().is_err());
    assert!(bench.fetch().is_err());
    assert_eq!(bench.asked(), 0);
    assert_eq!(bench.data.names(), [""; 0]);
}

#[test]
fn connects_once_a_day_and_remembers_what_it_found() {
    let bench = Bench::new("den");
    bench.release("0.2.0");
    assert_eq!(bench.look(TODAY), new([0, 2, 0]));
    assert_eq!(bench.asked(), 2);
    // Ďalšie spustenie v ten istý deň iba zopakuje, čo už vie.
    assert_eq!(bench.look(TODAY), new([0, 2, 0]));
    assert_eq!(bench.asked(), 0);
    assert_eq!(bench.look(TOMORROW), new([0, 2, 0]));
    assert_eq!(bench.asked(), 2);
    assert_eq!(bench.memory().checked, Some(TOMORROW.0));
    // Hodiny vrátené dozadu zisťovanie nezastavia.
    assert_eq!(bench.look(Day(5)), new([0, 2, 0]));
    assert_eq!(bench.asked(), 2);
    // Nová ZORA už spustenú verziu neponúka.
    let updated = Updater {
        running: Version([0, 2, 0]),
        ..bench.updater()
    };
    assert_eq!(updated.look(Day(5), &|| true), NOTHING);
}

#[test]
fn failed_attempt_counts_too() {
    let bench = Bench::new("vypadok");
    bench.look(TODAY).unwrap_err();
    assert_eq!(bench.asked(), 1);
    assert_eq!(bench.look(TODAY), NOTHING);
    assert_eq!(bench.asked(), 0);
    let memory = bench.memory();
    assert_eq!((memory.tried, memory.checked), (Some(TODAY.0), None));
}

#[test]
fn turned_off_it_connects_only_when_asked() {
    let bench = Bench::new("vypnute");
    bench.release("0.2.0");
    bench.change(|memory| memory.on = false);
    assert_eq!(bench.look(TODAY), NOTHING);
    assert_eq!(bench.asked(), 0);
    assert_eq!(bench.look_now(), new([0, 2, 0]));
    assert_eq!(bench.asked(), 2);
    // Vypnuté ostáva a samo nepripomína ani to, čo už vie.
    assert_eq!(bench.look(TODAY), NOTHING);
    assert_eq!(bench.look(TOMORROW), NOTHING);
    assert_eq!(bench.asked(), 0);
}

#[test]
fn damaged_memory_means_off() {
    let bench = Bench::new("pamat");
    bench.release("0.2.0");
    for text in ["", "{", "[]", r#"{"zistovat": "ano"}"#] {
        fs::write(bench.data.0.join("nova-verzia.json"), text).unwrap();
        assert_eq!(bench.look(TODAY), NOTHING, "{text}");
        assert!(!bench.memory().on);
    }
    assert_eq!(bench.asked(), 0);
    let newer = r#"{"zistovat": true, "pokus": null, "nove-pole": [1]}"#;
    fs::write(bench.data.0.join("nova-verzia.json"), newer).unwrap();
    assert_eq!(bench.look(TODAY), new([0, 2, 0]));
}

#[test]
fn what_cannot_be_remembered_does_not_connect() {
    let bench = Bench::new("disk");
    bench.release("0.2.0");
    let file = bench.beside.0.join("subor");
    fs::write(&file, "").unwrap();
    let updater = Updater {
        data: &file,
        ..bench.updater()
    };
    // Pamäť sa nedá ani prečítať, ani zapísať. Podľa systému je to vypnuté, alebo chyba.
    assert!(!matches!(updater.look(TODAY, &|| true), Ok(Answer::New(_))));
    assert!(updater.look_now(TODAY, &|| true).is_err());
    assert_eq!(bench.asked(), 0);
}

#[test]
fn same_and_older_version_is_nothing_new() {
    let bench = Bench::new("stare");
    for version in ["0.1.0", "0.0.9", "0.0.1"] {
        bench.release(version);
        assert_eq!(bench.look_now(), NOTHING, "{version}");
        assert_eq!(bench.memory().checked, Some(TODAY.0));
        assert!(bench.fetch().is_err());
    }
    // Kto podsunie starší zoznam, než ZORA už videla, neuspeje, hoci je v ňom vyššia verzia.
    bench.release("0.3.0");
    assert_eq!(bench.look_now(), new([0, 3, 0]));
    bench.release("0.2.0");
    assert!(bench.look_now().is_err());
    assert!(bench.fetch().is_err());
    assert_eq!(bench.beside.names(), [""; 0]);
    assert_eq!(bench.memory().seen, Some(Version([0, 3, 0])));
}

#[test]
fn list_with_a_wrong_signature_is_not_believed() {
    let bench = Bench::new("podpis");
    let good = list("0.2.0");
    let foreign = Signer::new().sign(good.as_bytes());
    let ours = bench.signer.sign(good.as_bytes());
    let changed = good.replace("0.2.0", "0.2.1");
    let long = " ".repeat(20_000);
    for (list, signature) in [
        (good.as_str(), foreign.as_str()),
        (&changed, &ours),
        (&good[..good.len() - 1], &ours),
        (&good, &ours[..ours.len() - 2]),
        (&good, ""),
        (&long, &ours),
    ] {
        bench
            .net
            .put("latest/download/zora-vydanie.json", list.as_bytes());
        bench
            .net
            .put("latest/download/zora-vydanie.podpis", signature.as_bytes());
        assert!(bench.look_now().is_err(), "{list}");
        assert!(bench.fetch().is_err());
    }
    let memory = bench.memory();
    assert_eq!((memory.checked, memory.seen), (None, None));
    assert_eq!(bench.beside.names(), [""; 0]);
}

#[test]
fn postponed_version_is_not_reminded_but_the_next_one_is() {
    let bench = Bench::new("odlozene");
    bench.release("0.2.0");
    assert_eq!(bench.look(TODAY), new([0, 2, 0]));
    bench.change(|memory| memory.skipped = memory.seen);
    assert_eq!(bench.look(TODAY), NOTHING);
    assert_eq!(bench.look(TOMORROW), NOTHING);
    // Kto sa opýta sám, dostane odpoveď.
    assert_eq!(bench.look_now(), new([0, 2, 0]));
    bench.release("0.2.1");
    assert_eq!(bench.look(TODAY), NOTHING);
    assert_eq!(bench.look(TOMORROW), new([0, 2, 1]));
}

#[test]
fn list_this_zora_cannot_use_is_for_the_person() {
    let bench = Bench::new("rucne");
    for list in [
        list("0.2.0").replace(r#""format": 1"#, r#""format": 2, "nove": []"#),
        list("0.2.0").replace("x64", "arm64"),
    ] {
        bench.net.publish(bench.signer, &list);
        assert_eq!(bench.look_now(), Ok(Answer::ByHand), "{list}");
        assert!(bench.fetch().is_err());
    }
}

#[test]
fn new_version_is_saved_beside_or_in_downloads() {
    let bench = Bench::new("ulozenie");
    bench.release("0.2.0");
    fs::write(bench.beside.0.join("Zora.exe"), "bežiaca").unwrap();
    let path = bench.fetch().unwrap();
    assert_eq!(path, bench.beside.0.join("Zora-0.2.0.exe"));
    assert_eq!(fs::read(&path).unwrap(), PROGRAM);
    // Bežiaci program sa nemení a rozrobený súbor neostal.
    let mut names = bench.beside.names();
    names.sort();
    assert_eq!(names, ["Zora-0.2.0.exe", "Zora.exe"]);
    assert_eq!(
        fs::read(bench.beside.0.join("Zora.exe")).unwrap(),
        "bežiaca".as_bytes()
    );
    assert_eq!(bench.asked(), 3);
    // Už stiahnutá sa iba znova overí.
    assert_eq!(bench.fetch(), Ok(path));
    assert_eq!(bench.asked(), 2);

    let folders = [bench.beside.0.join("nie-je"), bench.downloads.0.clone()];
    let path = bench.updater().fetch(TODAY, &folders, &|| true).unwrap();
    assert_eq!(path, bench.downloads.0.join("Zora-0.2.0.exe"));
    let nowhere = bench.updater().fetch(TODAY, &folders[..1], &|| true);
    assert!(nowhere.unwrap_err().contains("kam uložiť"));
}

#[test]
fn existing_file_is_never_overwritten() {
    let bench = Bench::new("existuje");
    bench.release("0.2.0");
    let path = bench.beside.0.join("Zora-0.2.0.exe");
    fs::write(&path, "niečo iné").unwrap();
    assert!(bench.fetch().unwrap_err().contains("už je"));
    assert_eq!(fs::read(&path).unwrap(), "niečo iné".as_bytes());
    assert_eq!(bench.beside.names().len(), 1);
    assert_eq!(bench.downloads.names(), [""; 0]);
}

#[test]
fn unverified_file_is_deleted() {
    let bench = Bench::new("neovereny");
    bench.release("0.2.0");
    let place = "download/v0.2.0/Zora.exe";
    let mut changed = PROGRAM.to_vec();
    changed[3] ^= 1;
    let longer = [PROGRAM, b"x"].concat();
    let short = &PROGRAM[..PROGRAM.len() - 1];
    for lies in [false, true] {
        bench.net.lies.set(lies);
        for content in [&changed, short, &[]] {
            bench.net.put(place, content);
            bench.fetch().unwrap_err();
            assert_eq!(bench.beside.names(), [""; 0]);
        }
    }
    bench.net.lies.set(false);
    bench.net.put(place, &longer);
    bench.fetch().unwrap_err();
    // Niekto súbor vymení tesne po overení.
    bench.net.put(place, PROGRAM);
    bench.net.swapped.set(true);
    bench.fetch().unwrap_err();
    assert_eq!(bench.beside.names(), [""; 0]);
    assert_eq!(bench.downloads.names(), [""; 0]);
    // Zvyšok po páde neprekáža.
    bench.net.swapped.set(false);
    fs::write(bench.beside.0.join("Zora-0.2.0.exe.cast"), "zvyšok").unwrap();
    bench.fetch().unwrap();
    assert_eq!(bench.beside.names(), ["Zora-0.2.0.exe"]);
}

#[test]
fn work_that_begins_stops_the_download() {
    let bench = Bench::new("praca");
    bench.release("0.2.0");
    assert!(bench.updater().look(TODAY, &|| false).is_err());
    assert_eq!(bench.asked(), 1);
    let left = Cell::new(2);
    let go_on = || left.replace(left.get().max(1) - 1) > 0;
    let folders = [bench.beside.0.clone()];
    assert!(bench.updater().fetch(TODAY, &folders, &go_on).is_err());
    assert_eq!(bench.asked(), 3);
    assert_eq!(bench.beside.names(), [""; 0]);
}
