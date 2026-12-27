//! Skúšky programu bez pevného odtlačku: kto takú výnimku mať smie, v akom poradí sa overuje súbor a čo
//! sa odmietne. Chrome je zo zabudovaného zoznamu, dôkazy o súbore sú vymyslené.

use std::cell::RefCell;
use std::io::Read;

use zora_core::programs::{
    Authority, EMBEDDED, Evidence, Package, Presence, Processor, Program, Programs, Signature,
    embedded, load,
};

const CHROME: &str = "program.chrome";
/// Prázdna značka, akú má v sebe pravý inštalátor.
const EMPTY_MARK: &[u8] = b"...Gact2.0Omaha\0\0\0...";
/// Prúd podpisu pravého súboru: za značkou je dĺžka nula.
const EMPTY_STREAM: &[u8] = b"podpis...Gact2.0Omaha\0\0...";
const CODE: &str = "{0A1B2C3D-0000-1111-2222-333344445555}";

fn on(processor: Processor) -> Program {
    let list: Programs = embedded().unwrap().on(processor);
    let mut programs = list.programs.into_iter();
    programs.find(|program| program.id == CHROME).unwrap()
}

/// Súbor, o ktorom sa všetko vie, a čo sa z neho postupne čítalo.
struct File {
    size: u64,
    signature: Result<Signature, String>,
    content: Vec<u8>,
    stream: Vec<u8>,
    package: Package,
    read: RefCell<Vec<&'static str>>,
}

/// Reťaz, v ktorej je kľúč uprostred: ten istý kľúč máva aj certifikát od ďalšej autority.
fn chain(key: &str) -> Vec<Authority> {
    let one = |name: &str, key: &str| Authority {
        name: name.to_owned(),
        key: key.to_owned(),
    };
    vec![one("prvá", "11"), one("známa", key), one("koreň", "22")]
}

impl File {
    fn good(program: &Program) -> Self {
        let latest = program.latest.as_ref().unwrap();
        let signer = program.signer.clone().unwrap();
        Self {
            size: program.size,
            signature: Ok(Signature {
                name: signer.clone(),
                organization: signer,
                issuers: chain(&latest.authority),
                stamp_issuers: chain(&latest.authority),
            }),
            content: EMPTY_MARK.to_vec(),
            stream: EMPTY_STREAM.to_vec(),
            package: Package {
                code: CODE.to_owned(),
                upgrade_code: program.installed.upgrade_code.clone().unwrap(),
                product: latest.product.clone(),
                manufacturer: latest.manufacturer.clone(),
                version: "160.0.8200.2".to_owned(),
                platform: "x64;1033".to_owned(),
            },
            read: RefCell::default(),
        }
    }
}

impl Evidence for File {
    fn size(&self) -> Result<u64, String> {
        self.read.borrow_mut().push("dĺžka");
        Ok(self.size)
    }

    fn signature(&self) -> Result<Signature, String> {
        self.read.borrow_mut().push("podpis");
        self.signature.clone()
    }

    fn content(&self) -> Result<Box<dyn Read + '_>, String> {
        self.read.borrow_mut().push("obsah");
        Ok(Box::new(&self.content[..]))
    }

    fn signature_stream(&self) -> Result<Vec<u8>, String> {
        self.read.borrow_mut().push("prúd podpisu");
        Ok(self.stream.clone())
    }

    fn package(&self) -> Result<Package, String> {
        self.read.borrow_mut().push("balík");
        Ok(self.package.clone())
    }
}

#[test]
fn verified_program_has_the_version_and_the_code_from_the_file() {
    let program = on(Processor::X64);
    assert_eq!(
        (program.exact_version(), program.title()),
        (None, program.name.clone())
    );
    let file = File::good(&program);
    let exact = program.verify(&file).unwrap();
    assert_eq!(
        *file.read.borrow(),
        // obsah dvakrát: raz surovo celý, raz posledných TAG_TAIL bajtov.
        ["dĺžka", "podpis", "obsah", "obsah", "prúd podpisu", "balík"]
    );
    assert_eq!(exact.exact_version(), Some("160.0.8200.2"));
    assert_eq!(exact.title(), format!("{} 160.0.8200.2", program.name));
    assert_eq!(exact.installed.key.as_deref(), Some(CODE));
    // Nič iné sa nezmenilo.
    let mut same = exact;
    (same.version, same.installed.key) = (program.version.clone(), None);
    assert_eq!(same, program);
}

#[test]
fn nothing_more_is_read_after_the_first_wrong_thing() {
    let program = on(Processor::X64);
    let [least, most] = program.latest.as_ref().unwrap().sizes;
    #[track_caller]
    fn refused(program: &Program, change: impl FnOnce(&mut File), part: &str, read: usize) {
        let mut file = File::good(program);
        change(&mut file);
        let reason = program.verify(&file).unwrap_err();
        assert!(
            reason.starts_with("súbor") && reason.contains(part),
            "{reason}"
        );
        assert_eq!(file.read.borrow().len(), read, "{reason}");
    }
    for size in [0, least - 1, most + 1] {
        refused(&program, |f| f.size = size, "bajtov", 1);
    }
    for size in [least, most] {
        let mut file = File::good(&program);
        file.size = size;
        assert!(program.verify(&file).is_ok());
    }
    let sign =
        |change: fn(&mut Signature)| move |f: &mut File| change(f.signature.as_mut().unwrap());
    let none = |f: &mut File| f.signature = Err("súbor nie je podpísaný".to_owned());
    refused(&program, none, "nie je podpísaný", 2);
    for name in ["Google Inc", "Google LLC ", "google llc", ""] {
        let change = move |f: &mut File| f.signature.as_mut().unwrap().name = name.to_owned();
        refused(&program, change, "niekto iný", 2);
    }
    // Meno aj organizáciu si vie do vlastného certifikátu napísať hocikto, autoritu nie.
    refused(&program, sign(|s| s.organization.clear()), "niekto iný", 2);
    refused(&program, sign(|s| drop(s.issuers.remove(1))), "autorita", 2);
    refused(&program, sign(|s| s.issuers.clear()), "autorita", 2);
    refused(&program, sign(|s| s.stamp_issuers.clear()), "pečiatky", 2);
    let foreign = sign(|s| drop(s.stamp_issuers.remove(1)));
    refused(&program, foreign, "pečiatky", 2);

    // Značka sa hľadá na troch miestach (celý súbor surovo, koniec podľa dĺžky, prúd podpisu) a rozhoduje
    // až najhorší nález, preto sa pred verdiktom prečíta obsah dvakrát aj prúd: päť čítaní.
    let added = |f: &mut File| f.content.extend(b"Gact2.0Omaha\0\x0Aetoken=abc");
    refused(&program, added, "vlastné nastavenia", 5);
    refused(&program, |f| f.content.clear(), "inak, než ZORA pozná", 5);

    // K balíku sa dostane až po všetkých troch, preto je čítaní šesť.
    let pack = |change: fn(&mut Package)| move |f: &mut File| change(&mut f.package);
    for change in [
        (|p| p.product.push_str(" Beta")) as fn(&mut Package),
        |p| p.manufacturer.push('.'),
        |p| p.upgrade_code = CODE.to_owned(),
        |p| p.upgrade_code.clear(),
    ] {
        refused(&program, pack(change), "nie je to Google Chrome", 6);
    }
    for platform in ["Arm64;1033", "Intel;1033", ";1033", "", "x64x;1033"] {
        let change = move |f: &mut File| f.package.platform = platform.to_owned();
        refused(&program, change, "procesora", 6);
    }
    for version in [
        "158.9.9999.999",
        "159.0.8154.112",
        "159",
        "",
        "160.x",
        "160.0.8200.2 ",
    ] {
        let change = move |f: &mut File| f.package.version = version.to_owned();
        refused(&program, change, "najmenej", 6);
    }
    refused(
        &program,
        pack(|p| p.version = "1".repeat(40)),
        "najmenej",
        6,
    );
    refused(&program, pack(|p| p.code = "x".to_owned()), "kód balíka", 6);
}

#[test]
fn settings_hidden_in_the_signature_stream_are_refused() {
    let program = on(Processor::X64);
    // Značka s dvoma bajtmi dĺžky (poradie od najvyššieho) a hodnotou.
    let mark = |length: usize, value: &[u8]| {
        let two = [(length >> 8) as u8, length as u8];
        [b"podpis", &b"Gact2.0Omaha"[..], &two, value].concat()
    };
    // Surovo je súbor čistý, ale v prúde podpisu je v uvedenej dĺžke nastavenie schované za nulou.
    let mut file = File::good(&program);
    file.stream = mark(22, b"\0&etoken=cudzia-sprava");
    let reason = program.verify(&file).unwrap_err();
    assert!(reason.contains("vlastné nastavenia"), "{reason}");
    assert_eq!(
        *file.read.borrow(),
        ["dĺžka", "podpis", "obsah", "obsah", "prúd podpisu"]
    );
    // Dĺžka nula, ale nastavenia hneď za ňou: zachytí ich surové čítanie prúdu.
    let mut file = File::good(&program);
    file.stream = mark(0, b"&etoken=cudzia-sprava\0");
    assert!(
        program
            .verify(&file)
            .unwrap_err()
            .contains("vlastné nastavenia")
    );
    // Nenulová dĺžka bez „=" nie je pravá prázdna značka → odmietnuť ako neznámu podobu.
    let mut file = File::good(&program);
    file.stream = mark(3, b"abc");
    assert!(
        program
            .verify(&file)
            .unwrap_err()
            .contains("inak, než ZORA pozná")
    );
    // Prúd bez značky ZORA tiež odmietne: číta si ju inak, než pozná.
    let mut file = File::good(&program);
    file.stream = b"iba podpis".to_vec();
    let reason = program.verify(&file).unwrap_err();
    assert!(reason.contains("inak, než ZORA pozná"), "{reason}");
}

/// Nastavenia na konci súboru za nulou (tak, ako ich číta inštalátor Google) ZORA odmietne, hoci surové
/// prezretie po prvú nulu by ich nevidelo. Mimo posledných TAG_TAIL bajtov sa taká značka nehľadá.
#[test]
fn settings_behind_a_null_at_the_end_of_the_file_are_refused() {
    let program = on(Processor::X64);
    // Značka s dĺžkou zahŕňajúcou nastavenia za nulou, na úplnom konci súboru.
    let value = b"\0&etoken=cudzia-sprava";
    let two = [(value.len() >> 8) as u8, value.len() as u8];
    let tag = [&b"Gact2.0Omaha"[..], &two, value].concat();
    let mut file = File::good(&program);
    // Obsah: prázdna značka (ako v pravom súbore) a na konci podvrhnutá značka za nulou.
    file.content = [b"...Gact2.0Omaha\0\0...".as_slice(), &tag].concat();
    let reason = program.verify(&file).unwrap_err();
    assert!(reason.contains("vlastné nastavenia"), "{reason}");

    // Tá istá značka za nulou ďalej než TAG_TAIL od konca, kým na konci (v okne inštalátora) je prázdna
    // značka ako v pravom súbore: surové prezretie sa pri nule zastaví a koniec súboru ju nevidí, preto
    // prejde (inštalátor nastavenia odtiaľ nečíta).
    let mut file = File::good(&program);
    file.content = [
        &tag[..],
        &vec![0; 100 * 1024],
        b"Gact2.0Omaha\0\0".as_slice(),
    ]
    .concat();
    assert!(program.verify(&file).is_ok(), "{:?}", program.verify(&file));
}

#[test]
fn lowest_version_is_still_accepted_and_an_older_one_is_not_replaced() {
    let program = on(Processor::X64);
    let mut file = File::good(&program);
    file.package.version = program.version.clone();
    assert!(program.verify(&file).is_ok());
    // Nainštalovaný Chrome sa aktualizuje sám, vyššia verzia preto nie je ničím zvláštna.
    for (version, expected) in [
        (program.version.as_str(), Presence::Same),
        ("171.0.9000.1", Presence::Same),
        ("100.0.4000.1", Presence::Older),
        ("?", Presence::Unclear),
    ] {
        assert_eq!(program.compare(Some(version)), expected, "{version}");
    }
}

#[test]
fn file_is_the_one_for_this_processor() {
    let (x64, arm) = (on(Processor::X64), on(Processor::Arm64));
    assert_eq!(
        [x64.file_name(), arm.file_name()],
        ["chrome-x64.msi", "chrome-arm64.msi"]
    );
    assert_ne!(x64.url, arm.url);
    assert_eq!(x64.address().unwrap().0, arm.address().unwrap().0);
    assert!(x64.megabytes().starts_with("asi "));
    let mut file = File::good(&arm);
    assert!(arm.verify(&file).unwrap_err().contains("procesora"));
    file.package.platform = "Arm64;1033".to_owned();
    assert!(arm.verify(&file).is_ok() && x64.verify(&file).is_err());
    // Program s odtlačkom od procesora nezávisí a pravidlá ho nepustia.
    let [x64, arm] = [Processor::X64, Processor::Arm64].map(|p| embedded().unwrap().on(p));
    let other = |list: Programs| list.programs.into_iter().find(|p| p.id != CHROME).unwrap();
    let (x64, arm) = (other(x64), other(arm));
    assert_eq!(x64, arm);
    assert!(x64.verify(&file).is_err());
}

/// Zabudovaný zoznam, v ktorom sa v zápise Chrome niečo zmení.
#[track_caller]
fn rejected(from: &str, to: &str, expected: &str) {
    let (name, text) = EMBEDDED;
    let (before, chrome) = text.split_at(text.find(CHROME).unwrap());
    assert!(chrome.contains(from), "{from}");
    let changed = format!("{before}{}", chrome.replacen(from, to, 1));
    let found = load(name, &changed).expect_err("zoznam mal byť odmietnutý");
    assert!(
        found.iter().any(|p| p.message.contains(expected)),
        "{found:?}"
    );
}

#[test]
fn only_one_program_may_go_without_a_hash() {
    let only = "smie mať iba program, ktorý určuje kód";
    // Ani v zozname, ktorý by niekto podstrčil, sa výnimka nedá rozšíriť ani oslabiť.
    rejected(CHROME, "program.iny", only);
    rejected(
        "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise64.msi",
        "https://dl.example.com/a.msi",
        only,
    );
    rejected(
        "\"signer\": \"Google LLC\"",
        "\"signer\": \"Google Inc\"",
        only,
    );
    rejected("\"signer\": \"Google LLC\"", "\"signer\": null", only);
    rejected("\"authority\": \"0", "\"authority\": \"1", only);
    rejected("{C1DFDF69", "{C1DFDF68", only);
    rejected(
        "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise_arm64.msi",
        "https://dl.example.com/a.msi",
        "na tom istom serveri",
    );
    rejected(
        "\"sizes\": [100000000, 500000000]",
        "\"sizes\": [1, 2]",
        "rozsah dĺžky",
    );
    rejected(
        "\"sizes\": [100000000, 500000000]",
        "\"sizes\": [100000000, 9000000000]",
        "mimo rozsahu",
    );
    rejected("\"kind\": \"msi\"", "\"kind\": \"exe\"", "iba balík MSI");
    rejected(
        "\"updates_itself\": true",
        "\"updates_itself\": false",
        "aktualizuje sám",
    );
    rejected(
        "\"key\": null",
        &format!("\"key\": \"{CODE}\""),
        "vopred nepozná",
    );
    rejected(
        "\"parameters\": \"\"",
        "\"parameters\": \"A=1\"",
        "parametre",
    );
    rejected(
        "\"sha256\": null",
        &format!("\"sha256\": \"{}\"", "0".repeat(64)),
        "odtlačok, alebo pravidlá",
    );
    rejected("Google\\\\Chrome", "Google\\\\..\\\\x", "priečinka");
    rejected("\"authority\":", "\"koren\":", "nedá prečítať");
}

#[test]
fn program_without_a_hash_and_without_rules_is_refused() {
    let (name, text) = EMBEDDED;
    let hash = text.find("\"sha256\": \"").unwrap();
    let changed = format!("{}\"sha256\": null{}", &text[..hash], &text[hash + 76..]);
    let found = load(name, &changed).unwrap_err();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].message.contains("odtlačok, alebo pravidlá"),
        "{found:?}"
    );
}
