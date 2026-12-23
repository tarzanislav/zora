//! Podpis vydania na skutočnom Windows: čo podpíšu skripty vlastníka, to ZORA prijme, a nič iné.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use zora_core::release::{Architecture, LIST, Release, SIGNATURES, Version, newer};
use zora_core::signed::{Crypto, Digest, Keys, PublicKey, Refusal, Signature};
use zora_core::stamp::Stamp;

use crate::signature::Cng;
use crate::tests::{message, permitted};

/// Základný bod krivky P-256, teda platný verejný kľúč, ku ktorému sa nič nepodpisuje.
const POINT: &str = "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
                     4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
/// Bod s opačným znamienkom, tiež platný.
const OPPOSITE: &str = "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
                        b01cbd1c01e58065711814b583f061e9d431cca994cea1313449bf97c840ae0a";

fn keys_file(main: &str, backup: &str) -> String {
    format!("hlavny: {main}\nzalozny: {backup}\n")
}

fn sha256(mut data: impl Read) -> (u64, String) {
    let (size, digest) = Cng.sha256(&mut data).unwrap();
    (size, digest.to_string())
}

#[test]
fn known_digests() {
    let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let million = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
    assert_eq!(sha256(&b""[..]), (0, empty.to_owned()));
    assert_eq!(sha256(&b"abc"[..]), (3, abc.to_owned()));
    assert_eq!(sha256(b"a".chain(&b"bc"[..])), (3, abc.to_owned()));
    // Viac, než sa zmestí do jednej časti.
    let long = std::io::repeat(b'a').take(1_000_000);
    assert_eq!(sha256(long), (1_000_000, million.to_owned()));
}

#[test]
fn key_outside_the_curve_is_an_error_and_an_empty_signature_is_not_valid() {
    let keys = Keys::parse(&keys_file(POINT, OPPOSITE)).unwrap();
    let message = Digest([7; 32]);
    for key in keys.as_slice() {
        for signature in [[0; 64], [1; 64], [0xff; 64]] {
            assert_eq!(Cng.verify(key, &message, &Signature(signature)), Ok(false));
        }
        let mut wrong = key.0;
        wrong[63] ^= 1;
        for key in [wrong, [0; 64], [0xff; 64]] {
            let result = Cng.verify(&PublicKey(key), &message, &Signature([1; 64]));
            assert!(result.is_err(), "{result:?}");
        }
    }
}

/// Windows PowerShell, ktorý má každý počítač, a novší PowerShell.
const SHELLS: [&str; 2] = ["powershell", "pwsh"];

fn scripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nastroje")
}

fn shell(program: &str, args: &[&str], input: &str) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass"])
        .args(args)
        // Cestu k modulom zdedenú od novšieho PowerShellu by starší nepoužil správne.
        .env_remove("PSModulePath")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Skript, ktorý skončil skôr, vstup nečíta.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    let text = [output.stdout, output.stderr].concat();
    let text = String::from_utf8_lossy(&text).into_owned();
    if output.status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}

fn script(program: &str, name: &str, args: &[&str], input: &str) -> Result<String, String> {
    let path = scripts().join(name);
    let bytes = fs::read(&path).unwrap();
    // Bez značky na začiatku by Windows PowerShell čítal diakritiku zle.
    assert!(bytes.starts_with("\u{feff}".as_bytes()), "{name}");
    let path = path.to_str().unwrap();
    shell(program, &[&["-File", path], args].concat(), input)
}

/// Verejný kľúč z výpisu skriptu, prvý za miestom `after`.
fn printed_key(text: &str, after: &str, name: &str) -> String {
    let (_, rest) = text.split_once(after).expect(after);
    let start = format!("{name}: ");
    let mut lines = rest.lines().filter_map(|line| line.strip_prefix(&start));
    lines.next().expect(text).trim().to_owned()
}

/// Súbor, ktorý má z programu iba to, čo skripty čítajú: druh procesora a pečiatku.
fn program(keys: &str) -> Vec<u8> {
    let mut bytes = vec![0; 0x100];
    bytes[0x3c] = 0x80;
    bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    bytes.extend((0..3_000_000_u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8));
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let stamp = format!(
        "ZORA-PECIATKA\nverzia: 9.8.7\ncommit: {commit}\n# x\n{keys}ZORA-PECIATKA-KONIEC\n"
    );
    bytes.extend(stamp.bytes());
    bytes.extend([0; 100]);
    assert_eq!(Stamp::find(&bytes).unwrap().commit, commit);
    bytes
}

const CLEAN: &str = r"
    $ErrorActionPreference = 'Stop'
    $kde = [Security.Cryptography.CngProvider]::new('Microsoft Software Key Storage Provider')
    foreach ($meno in 'ZORA-hlavny', 'ZORA-zalozny') {
        if ([Security.Cryptography.CngKey]::Exists($meno, $kde)) { [Security.Cryptography.CngKey]::Open($meno, $kde).Delete() }
    }
    Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq 'CN=ZORA skuska' | ForEach-Object { Remove-Item $_.PSPath -DeleteKey }
";
const CERTIFICATE: &str = r"
    $ErrorActionPreference = 'Stop'
    $null = New-SelfSignedCertificate -Subject 'CN=ZORA skuska' -CertStoreLocation Cert:\CurrentUser\My `
        -KeyAlgorithm ECDSA_nistP256 -CurveExport CurveName -KeyExportPolicy NonExportable -Type Custom -KeyUsage DigitalSignature
";

/// Podpísaný priečinok a to, čím sa kontroluje.
struct Signed<'a> {
    folder: &'a Path,
    keys: Keys,
}

impl Signed<'_> {
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.folder.join(name)).unwrap()
    }

    fn accept(&self, list: &[u8], signatures: &[u8]) -> Result<Release, Refusal> {
        newer(&Cng, &self.keys, list, signatures, Version([9, 8, 6]), 0)
    }

    /// Prijme zoznam aj program a vráti súbor s podpismi.
    fn accepted(&self) -> (Vec<u8>, Vec<u8>) {
        let (list, signatures) = (self.read(LIST), self.read(SIGNATURES));
        let release = self.accept(&list, &signatures).unwrap();
        assert_eq!(release.version, Version([9, 8, 7]));
        assert_eq!(release.files[0].architecture, Architecture::X64);
        let program = fs::File::open(self.folder.join("Zora.exe")).unwrap();
        assert_eq!(release.files[0].check(&Cng, program), Ok(()));
        let mut changed = self.read("Zora.exe");
        changed[1000] ^= 1;
        assert_eq!(
            release.files[0].check(&Cng, changed.as_slice()),
            Err(Refusal::DifferentFile)
        );
        (list, signatures)
    }

    /// Skutočný výpočet odmietne každú jednu zmenu zoznamu aj podpisu.
    fn every_change_is_refused(&self) {
        let (list, signatures) = self.accepted();
        let refused = |list: &[u8], signatures: &[u8]| {
            let result = self.accept(list, signatures);
            assert_eq!(result, Err(Refusal::BadSignature));
        };
        for index in 0..list.len() {
            let mut changed = list.clone();
            changed[index] ^= 1;
            refused(&changed, &signatures);
        }
        for index in (0..signatures.len()).filter(|&index| signatures[index].is_ascii_hexdigit()) {
            let mut changed = signatures.clone();
            changed[index] = if changed[index] == b'0' { b'1' } else { b'0' };
            refused(&list, &changed);
        }
        refused(&list[..list.len() - 1], &signatures);
        refused(&[&list, &b"\n"[..]].concat(), &signatures);
        let foreign = Keys::parse(&keys_file(POINT, OPPOSITE)).unwrap();
        let result = newer(&Cng, &foreign, &list, &signatures, Version([0, 0, 0]), 0);
        assert_eq!(result, Err(Refusal::BadSignature));
    }
}

#[test]
#[ignore = "vytvára kľúče a certifikát v úložisku Windows"]
fn release_signed_by_the_scripts_is_accepted_and_nothing_else() {
    let _one = permitted();
    let folder = std::env::temp_dir().join("zora-podpis");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let keys_path = folder.join("kluce.txt");
    let (at, keys_at) = (folder.to_str().unwrap(), keys_path.to_str().unwrap());
    shell("powershell", &["-Command", CLEAN], "").unwrap();
    shell("powershell", &["-Command", CERTIFICATE], "").unwrap();

    for program_shell in SHELLS {
        let run = |name, args: &[&str], input| script(program_shell, name, args, input);
        let common = ["-Priecinok", at, "-SuborKlucov", keys_at];
        let sign = |key: &[&str], input| run("podpis-vydanie.ps1", &[&common, key].concat(), input);
        let verify = || run("over-vydanie.ps1", &common, "");
        let main = ["-Ktory", "hlavny", "-Kde", "skuska"];
        let backup = ["-Ktory", "zalozny", "-Kde", "certifikat"];

        // Hlavný kľúč vytvorí skript, záložný akoby program od výrobcu. V druhom kole sa nájdu.
        let main_key = printed_key(&run("vytvor-kluc.ps1", &main, "\n").unwrap(), "", "hlavny");
        let same_device = ["-Ktory", "zalozny", "-Kde", "skuska"];
        assert!(run("vytvor-kluc.ps1", &same_device, "\n").is_err());
        let text = run("vytvor-kluc.ps1", &backup, "").unwrap();
        let backup_key = printed_key(&text, "CN=ZORA skuska", "zalozny");

        let keys = keys_file(&main_key, &backup_key);
        let signed = Signed {
            folder: &folder,
            keys: Keys::parse(&keys).unwrap(),
        };
        fs::write(&keys_path, &keys).unwrap();
        fs::write(folder.join("Zora.exe"), program(&keys)).unwrap();
        for name in [LIST, SIGNATURES] {
            let _ = fs::remove_file(folder.join(name));
        }

        // Bez súhlasu nevznikne nič.
        for answer in ["\n", "ano\n", "9.8.6\n"] {
            sign(&main, answer).unwrap_err();
            assert!(!folder.join(LIST).exists() && !folder.join(SIGNATURES).exists());
        }
        sign(&main, "9.8.7\n").unwrap();
        signed.every_change_is_refused();
        let text = verify().unwrap();
        assert!(text.contains("V PORIADKU"), "{text}");
        sign(&main, "9.8.7\n").unwrap_err();

        // Záložný kľúč pridá svoj podpis k tomu istému zoznamu a stačí aj sám.
        let (list, first) = signed.accepted();
        sign(&backup, "9.8.7\n").unwrap();
        let (same_list, both) = signed.accepted();
        assert_eq!(list, same_list);
        assert!(both.starts_with(&first) && both.len() == 2 * first.len());
        fs::write(folder.join(SIGNATURES), &both[first.len()..]).unwrap();
        signed.every_change_is_refused();
        verify().unwrap();

        // Nezávislé overenie odmietne to isté čo ZORA.
        for name in ["Zora.exe", LIST, SIGNATURES] {
            let good = signed.read(name);
            for place in [good.len() / 3, good.len() - 5] {
                let mut bad = good.clone();
                bad[place] = if bad[place] == b'1' { b'2' } else { b'1' };
                fs::write(folder.join(name), bad).unwrap();
                let text = verify().unwrap_err();
                assert!(!text.contains("V PORIADKU"), "{name}: {text}");
            }
            fs::write(folder.join(name), good).unwrap();
        }
        fs::write(&keys_path, keys_file(POINT, OPPOSITE)).unwrap();
        verify().unwrap_err();
        fs::write(&keys_path, keys_file("", "")).unwrap();
        verify().unwrap_err();
        sign(&backup, "9.8.7\n").unwrap_err();
        fs::write(&keys_path, &keys).unwrap();
        verify().unwrap();
        message(
            "notice",
            "Podpis vydania",
            &[format!("{program_shell}: prešlo")],
        );
    }
    shell("powershell", &["-Command", CLEAN], "").unwrap();
    fs::remove_dir_all(&folder).unwrap();
}
