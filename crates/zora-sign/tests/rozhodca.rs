//! Nezávislý rozhodca: čo podpíšeme my, overí OpenSSL, a čo podpíše OpenSSL, overíme my. SLH-DSA pozná až
//! od verzie 3.5. Na stroji so staršou ostáva iba podpis od OpenSSL uložený vo vzoroch (`vzory.rs`).
//!
//! Program určuje premenná `ZORA_OPENSSL`, inak je to `openssl` z cesty.

use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::process::Command;

use zora_sign::dvojpodpis::{self, TajneKluce, VerejneKluce};

const CONTEXT: &str = "ZORA vydanie v1";
const LIST: &[u8] = b"{ \"druh\": \"zora-vydanie\" }\n";
/// Začiatok verejného kľúča v DER: bod P-384 (RFC 5480) a SLH-DSA-SHA2-128s (RFC 9814).
const P384: [u8; 23] = [
    0x30, 0x76, 0x30, 0x10, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x05, 0x2b,
    0x81, 0x04, 0x00, 0x22, 0x03, 0x62, 0x00,
];
const SLHDSA: [u8; 18] = [
    0x30, 0x30, 0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x14, 0x03,
    0x21, 0x00,
];

/// OpenSSL s pracovným priečinkom.
struct Referee {
    program: String,
    folder: PathBuf,
}

impl Referee {
    fn run(&self, args: &str) -> Result<Vec<u8>, String> {
        // Medzeru má iba účel podpisu, preto sa dopĺňa až tu.
        let args = args.split(' ').map(|arg| arg.replace("UCEL", CONTEXT));
        let output = Command::new(&self.program)
            .args(args)
            .current_dir(&self.folder)
            .output()
            .unwrap();
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    fn write(&self, name: &str, content: &[u8]) {
        fs::write(self.folder.join(name), content).unwrap();
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.folder.join(name)).unwrap()
    }

    /// Či podľa OpenSSL sedí podpis P-384 a podpis SLH-DSA.
    fn verifies(&self, message: &[u8]) -> (bool, bool) {
        self.write("sprava", message);
        let start = "pkeyutl -verify -pubin -keyform DER -rawin -in sprava -inkey";
        let first = self.run(&format!(
            "{start} p384.der -sigfile p384.sig -digest sha384"
        ));
        let second = self.run(&format!(
            "{start} slhdsa.der -sigfile slhdsa.sig -pkeyopt context-string:UCEL"
        ));
        (first.is_ok(), second.is_ok())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Vec<u8> {
    let byte = |index| u8::from_str_radix(&text[index..index + 2], 16).unwrap();
    (0..text.len()).step_by(2).map(byte).collect()
}

/// Podpis P-384 v DER, ako ho chce OpenSSL.
fn to_der(signature: &[u8; 96]) -> Vec<u8> {
    let mut numbers = Vec::new();
    for number in signature.chunks(48) {
        let start = number.iter().position(|&byte| byte != 0).unwrap();
        let sign = if number[start] & 0x80 == 0 {
            &[][..]
        } else {
            &[0]
        };
        let number = [sign, &number[start..]].concat();
        numbers.extend([2, number.len() as u8]);
        numbers.extend(number);
    }
    [&[0x30, numbers.len() as u8][..], &numbers].concat()
}

fn from_der(der: &[u8]) -> [u8; 96] {
    let mut signature = [0; 96];
    let mut rest = &der[2..];
    for place in signature.chunks_mut(48) {
        let (number, after) = rest[2..].split_at(usize::from(rest[1]));
        let number = &number[number.len().saturating_sub(48)..];
        place[48 - number.len()..].copy_from_slice(number);
        rest = after;
    }
    signature
}

fn version(program: &str) -> Option<(u32, u32, String)> {
    let output = Command::new(program).arg("version").output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut numbers = text.strip_prefix("OpenSSL ")?.split('.');
    let mut number = || numbers.next()?.parse().ok();
    Some((number()?, number()?, text.trim().to_owned()))
}

#[test]
#[ignore = "potrebuje program OpenSSL 3.5 alebo novší"]
fn openssl_agrees_in_both_directions() {
    let program = std::env::var("ZORA_OPENSSL").unwrap_or_else(|_| "openssl".to_owned());
    let found = version(&program);
    let text = match &found {
        Some((major, minor, text)) if (*major, *minor) >= (3, 5) => text,
        other => {
            let other = other.as_ref().map_or("žiadny", |(_, _, text)| text);
            println!(
                "\n::warning title=Rozhodca OpenSSL::na stroji je {other}, platí iba uložený vzor"
            );
            return;
        }
    };
    let folder = std::env::temp_dir().join(format!("zora-rozhodca-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let referee = Referee { program, folder };
    ours_for_openssl(&referee);
    openssl_for_us(&referee);
    remove(&referee.folder);
    println!("\n::notice title=Rozhodca OpenSSL::{text}: podpisy sedia oboma smermi");
}

fn remove(folder: &Path) {
    fs::remove_dir_all(folder).unwrap();
}

fn ours_for_openssl(referee: &Referee) {
    let random = RandomState::new();
    let seed: Vec<u8> = (0..13)
        .flat_map(|n| random.hash_one(n).to_le_bytes())
        .collect();
    let keys = TajneKluce::z_nahody(&seed.try_into().unwrap());
    let (p384, slhdsa) = keys.verejne();
    let signature = keys.podpis(CONTEXT, LIST, &[5; 16]).unwrap();
    let (first, second) = dvojpodpis::rozober(&signature).unwrap();
    referee.write("p384.der", &[&P384[..], &from_hex(&p384)].concat());
    referee.write("slhdsa.der", &[&SLHDSA[..], &from_hex(&slhdsa)].concat());
    referee.write("p384.sig", &to_der(&first));
    referee.write("slhdsa.sig", &second);
    let message = [CONTEXT.as_bytes(), b"\n", LIST].concat();
    assert_eq!(referee.verifies(&message), (true, true));
    let changed = [&message[..], b" "].concat();
    assert_eq!(referee.verifies(&changed), (false, false));
}

fn openssl_for_us(referee: &Referee) {
    let message = [CONTEXT.as_bytes(), b"\n", LIST].concat();
    referee.write("sprava", &message);
    for command in [
        "genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-384 -out p384.pem",
        "genpkey -algorithm SLH-DSA-SHA2-128s -out slhdsa.pem",
        "pkey -in p384.pem -pubout -outform DER -out p384.der",
        "pkey -in slhdsa.pem -pubout -outform DER -out slhdsa.der",
        "pkeyutl -sign -rawin -in sprava -inkey p384.pem -digest sha384 -out p384.sig",
        "pkeyutl -sign -rawin -in sprava -inkey slhdsa.pem -pkeyopt context-string:UCEL -out slhdsa.sig",
    ] {
        if let Err(error) = referee.run(command) {
            panic!("{command}: {error}");
        }
    }
    let public = |name: &str, start: &[u8]| {
        let der = referee.read(name);
        hex(der.strip_prefix(start).expect("iný tvar verejného kľúča"))
    };
    let (p384, slhdsa) = (public("p384.der", &P384), public("slhdsa.der", &SLHDSA));
    let keys = VerejneKluce {
        p384: &p384,
        slhdsa: &slhdsa,
    };
    let first = from_der(&referee.read("p384.sig"));
    let second = referee.read("slhdsa.sig");
    let signature = dvojpodpis::do_textu(&first, &second);
    assert_eq!(dvojpodpis::over(&keys, CONTEXT, LIST, &signature), Ok(()));
    let changed = [LIST, b" "].concat();
    assert!(dvojpodpis::over(&keys, CONTEXT, &changed, &signature).is_err());
    assert!(dvojpodpis::over(&keys, "ZORA programy v1", LIST, &signature).is_err());
}
