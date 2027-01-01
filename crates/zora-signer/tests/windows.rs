//! Nástroj a skripty vlastníka na skutočnom Windows: čo podpíšu, to ZORA prijme, a nič iné. Kľúče sú
//! skúšobné, vzniknú v behu a na konci sa zmažú.

#![cfg(windows)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use zora_core::release::{Architecture, LIST, Release, SIGNATURE, SITE, Version, newer};
use zora_core::signed::{Digest, Keys, Refusal, SIGNATURE_SIZE};
use zora_core::stamp::Stamp;
use zora_sign::{Odtlacok, sha2};
use zora_win::hash::Cng;

/// Hotový nástroj.
const TOOL: &str = env!("CARGO_BIN_EXE_Zora-podpis");

/// Platná dvojica, ktorou sa nič nepodpisuje: základný bod krivky P-384 (SP 800-186) a ľubovoľné bajty.
const POINT: &str = "04aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7\
                     3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f";
/// Bod s opačným znamienkom, tiež platný.
const OPPOSITE: &str = "04aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7\
                        c9e821b569d9d390a26167406d6d23d6070be242d765eb831625ceec4a0f473ef59f4e30e2817e6285bce2846f15f1a0";
const OTHER: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// Súbor s kľúčmi; v dvojici je kľúč P-384 a SLH-DSA.
fn keys_file(main: (&str, &str), backup: (&str, &str)) -> String {
    format!(
        "hlavny-p384: {}\nhlavny-slhdsa: {}\nzalozny-p384: {}\nzalozny-slhdsa: {}\n",
        main.0, main.1, backup.0, backup.1
    )
}

/// Skúška mení úložisko kľúčov a priečinok konta, preto beží iba s povolením.
fn permitted() {
    assert!(
        std::env::var("ZORA_ALLOW_SYSTEM_CHANGES").as_deref() == Ok("1"),
        "táto skúška mení nastavenia Windows, preto nič neurobila; spúšťaj ju iba na jednorazovom stroji s \
         ZORA_ALLOW_SYSTEM_CHANGES=1"
    );
}

/// Správa viditeľná priamo pri zmene na GitHube.
fn message(title: &str, text: &str) {
    println!("\n::notice title={title}::{text}");
}

fn sha256(data: &[u8]) -> String {
    Digest(sha2::Sha256::z(data).try_into().unwrap()).to_string()
}

/// Windows PowerShell, ktorý má každý počítač, a novší PowerShell.
const SHELLS: [&str; 2] = ["powershell", "pwsh"];

/// Skripty v repozitári.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nastroje")
}

/// Priečinok vlastníka, s ktorým skripty pracujú.
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("ZORA-podpis")
}

const SCRIPTS: [&str; 6] = [
    "spolocne.ps1",
    "vytvor-kluc.ps1",
    "podpis-vydanie.ps1",
    "over-vydanie.ps1",
    "zaloha-klucov.ps1",
    "obnova-klucov.ps1",
];

/// Urobí si kópiu skriptov a nástroja ako vlastník. Jediná zmena: hardvérový kľúč zastúpi kľúč, ktorý má Windows
/// na disku.
fn copy_scripts() {
    let folder = home().join("nastroje");
    fs::create_dir_all(&folder).unwrap();
    for name in SCRIPTS {
        let text = fs::read_to_string(repository().join(name)).unwrap();
        // Bez značky na začiatku by Windows PowerShell čítal diakritiku zle.
        assert!(text.starts_with('\u{feff}'), "{name}");
        let hardware = "Microsoft Smart Card Key Storage Provider";
        let places = text.matches(hardware).count();
        assert_eq!(places, usize::from(name == "spolocne.ps1"), "{name}");
        let text = text.replace(hardware, "Microsoft Software Key Storage Provider");
        fs::write(folder.join(name), text).unwrap();
    }
    fs::copy(TOOL, folder.join("Zora-podpis.exe")).unwrap();
}

fn shell(program: &str, args: &[&str], input: &str) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass"])
        .args(args)
        // Cestu k modulom zdedenú od novšieho PowerShellu by starší nepoužil správne.
        .env_remove("PSModulePath");
    run(&mut command, input)
}

fn run(command: &mut Command, input: &str) -> Result<String, String> {
    let mut child = command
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
    let path = home().join("nastroje").join(name);
    let path = path.to_str().unwrap();
    let start = Instant::now();
    let result = shell(program, &[&["-File", path], args].concat(), input);
    println!("{program} {name} {args:?}: {:.1?}", start.elapsed());
    result
}

/// Skript sa zastavil a v dôvode je toto slovo. Bez medzier: PowerShell dlhú chybu zalomí kdekoľvek.
#[track_caller]
fn refused(result: Result<String, String>, word: &str) {
    let text = result.unwrap_err();
    let dense: String = text.split_whitespace().collect();
    assert!(dense.contains(word), "chýba {word}: {text}");
    assert!(!dense.contains("VPORIADKU"), "{text}");
}

const VERSION: Version = Version([9, 8, 7]);
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// Súbor, ktorý má z programu iba to, čo skripty čítajú: druh procesora a pečiatku.
fn program(version: &str, tag: &str, site: &str, keys: &str) -> Vec<u8> {
    let mut bytes = vec![0; 0x100];
    bytes[0x3c] = 0x80;
    bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    bytes.extend((0..3_000_000_u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8));
    let stamp = format!(
        "ZORA-PECIATKA\nverzia: {version}\ncommit: {COMMIT}\nvydanie: {tag}\nadresa: {site}\n# x\n\
         {keys}ZORA-PECIATKA-KONIEC\n"
    );
    bytes.extend(stamp.bytes());
    bytes.extend([0; 100]);
    assert_eq!(Stamp::find(&bytes).unwrap().tag, tag);
    bytes
}

const CLEAN: &str = r"
    $ErrorActionPreference = 'Stop'
    $kde = [Security.Cryptography.CngProvider]::new('Microsoft Software Key Storage Provider')
    foreach ($meno in 'ZORA-hlavny', 'ZORA-zalozny') {
        if ([Security.Cryptography.CngKey]::Exists($meno, $kde)) { [Security.Cryptography.CngKey]::Open($meno, $kde).Delete() }
    }
    Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -in 'CN=ZORA-zalozny', 'CN=Cudzi', 'CN=Vytiahnuty' | ForEach-Object {
        $cesta = $_.PSPath
        try { Remove-Item $cesta -DeleteKey } catch { if (Test-Path $cesta) { Remove-Item $cesta } }
    }
";

/// Záložný kľúč akoby od výrobcu, cudzí certifikát a certifikát, ktorého kľúč práve nie je zasunutý.
const CERTIFICATES: &str = r"
    $ErrorActionPreference = 'Stop'
    foreach ($meno in 'ZORA-zalozny', 'Cudzi', 'Vytiahnuty') {
        $posledny = New-SelfSignedCertificate -Subject ('CN=' + $meno) -CertStoreLocation Cert:\CurrentUser\My `
            -KeyAlgorithm ECDSA_nistP384 -CurveExport CurveName -KeyExportPolicy NonExportable -Type Custom -KeyUsage DigitalSignature
    }
    [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey($posledny).Key.Delete()
";
/// Vytiahne aj záložný.
const UNPLUG: &str = r"
    $ErrorActionPreference = 'Stop'
    $certifikat = Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq 'CN=ZORA-zalozny'
    [Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey($certifikat).Key.Delete()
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

    fn accept(&self, list: &[u8], signature: &[u8]) -> Result<Release, Refusal> {
        newer(&self.keys, list, signature, Version([9, 8, 6]), None)
    }

    /// Prijme zoznam aj program a vráti zoznam a podpis.
    fn accepted(&self) -> (Vec<u8>, Vec<u8>) {
        let (list, signature) = (self.read(LIST), self.read(SIGNATURE));
        assert_eq!(signature.len(), SIGNATURE_SIZE);
        let release = self.accept(&list, &signature).unwrap();
        assert_eq!(release.version, VERSION);
        assert_eq!(release.files[0].architecture, Architecture::X64);
        let program = fs::File::open(self.folder.join("Zora.exe")).unwrap();
        assert_eq!(release.files[0].check(&Cng, program), Ok(()));
        let mut changed = self.read("Zora.exe");
        changed[1000] ^= 1;
        assert_eq!(
            release.files[0].check(&Cng, changed.as_slice()),
            Err(Refusal::DifferentFile)
        );
        (list, signature)
    }

    /// Zmenu zoznamu aj ktoréhokoľvek z podpisov ZORA odmietne. Všetky miesta skúša `zora-core`.
    fn changes_are_refused(&self) {
        let (list, signature) = self.accepted();
        let refused = |list: &[u8], signature: &[u8]| {
            let result = self.accept(list, signature);
            assert_eq!(result, Err(Refusal::BadSignature));
        };
        for index in (0..list.len()).step_by(23) {
            let mut changed = list.clone();
            changed[index] ^= 1;
            refused(&changed, &signature);
        }
        for index in (45..signature.len()).step_by(331) {
            let mut changed = signature.clone();
            changed[index] = if changed[index] == b'0' { b'1' } else { b'0' };
            refused(&list, &changed);
        }
        refused(&list[..list.len() - 1], &signature);
        refused(&[&list, &b"\n"[..]].concat(), &signature);
        let foreign = Keys::parse(&keys_file((POINT, OTHER), (OPPOSITE, OTHER))).unwrap();
        let result = newer(&foreign, &list, &signature, Version([0, 0, 0]), None);
        assert_eq!(result, Err(Refusal::BadSignature));
    }
}

/// Riadok zo súboru s kľúčmi.
fn key<'t>(keys: &'t str, name: &str) -> &'t str {
    let mut lines = keys.lines();
    lines
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
        .unwrap()
}

/// Priečinok na inom disku. Keď stroj druhý nemá, zastúpi ho ten istý disk cez sieť.
fn other_disk() -> PathBuf {
    let home = home().to_str().unwrap()[..1].to_ascii_uppercase();
    let letters = ('D'..='Z').map(|letter| letter.to_string());
    let letters = letters.filter(|letter| *letter != home);
    let roots = letters.map(|letter| format!(r"{letter}:\"));
    let network = format!(r"\\localhost\{home}$\");
    let mut folders = roots
        .chain([network])
        .map(|root| Path::new(&root).join("zora-usb"));
    let found = folders.find(|folder| {
        let _ = fs::remove_dir_all(folder);
        fs::create_dir(folder).is_ok()
    });
    found.expect("stroj nemá druhý disk ani sieť")
}

fn tool(args: &[&str], input: &str) -> Result<String, String> {
    run(Command::new(TOOL).args(args), input)
}

#[test]
#[ignore = "vytvára kľúče a certifikáty v úložisku Windows"]
fn release_signed_by_the_scripts_is_accepted_and_nothing_else() {
    permitted();
    let folder = home().join("vydanie");
    let (own_keys, old_program) = (home().join("moje-kluce.txt"), home().join("Zora.exe"));
    let (secrets, approved) = (home().join("kluce"), home().join("moj-nastroj.txt"));
    let release = |keys: &str| program("9.8.7", "v9.8.7", SITE, keys);
    let tool_digest = sha256(&fs::read(TOOL).unwrap());

    for program_shell in SHELLS {
        let _ = fs::remove_dir_all(home());
        fs::create_dir_all(&folder).unwrap();
        copy_scripts();
        shell("powershell", &["-Command", CLEAN], "").unwrap();
        shell("powershell", &["-Command", CERTIFICATES], "").unwrap();
        let run = |name, args: &[&str], input| script(program_shell, name, args, input);
        let sign = |key: &[&str], input| run("podpis-vydanie.ps1", key, input);
        let verify = || run("over-vydanie.ps1", &[], "");
        let main = ["-Ktory", "hlavny"];
        let backup = ["-Ktory", "zalozny", "-Kde", "certifikat"];

        // Nástroj sa nespustí, kým ho vlastník neschváli podľa odtlačku, ani keď ho potom niekto vymení.
        let short = format!("{}\n", &tool_digest[..15]);
        for answer in ["\n", "0123456789abcdef\n", &short] {
            refused(run("vytvor-kluc.ps1", &main, answer), "nesed");
            assert!(!approved.exists() && !secrets.exists());
        }
        // Hlavný kľúč P-384 vytvorí skript, záložný akoby program od výrobcu.
        let yes = format!("{}\n\n", tool_digest[..20].to_uppercase());
        run("vytvor-kluc.ps1", &main, &yes).unwrap();
        assert_eq!(fs::read_to_string(&approved).unwrap(), tool_digest);
        let own_tool = home().join("nastroje").join("Zora-podpis.exe");
        fs::write(&own_tool, [&fs::read(TOOL).unwrap()[..], b"x"].concat()).unwrap();
        for name in ["vytvor-kluc.ps1", "podpis-vydanie.ps1"] {
            refused(run(name, &main, ""), "nepodpisuj");
        }
        refused(verify(), "nepodpisuj");
        fs::copy(TOOL, &own_tool).unwrap();

        refused(
            run("vytvor-kluc.ps1", &["-Ktory", "zalozny"], "\n"),
            "hlavny",
        );
        let text = run("vytvor-kluc.ps1", &backup, "").unwrap();
        assert!(
            !text.contains("Cudzi") && !text.contains("Vytiahnuty"),
            "{text}"
        );
        let keys = fs::read_to_string(&own_keys).unwrap().replace('\r', "");
        let trusted = Keys::parse(&keys).unwrap();
        assert_eq!(trusted.as_slice().len(), 2);
        for pair in trusted.as_slice() {
            pair.check().unwrap();
        }
        let signed = Signed {
            folder: &folder,
            keys: trusted,
        };
        let (main_key, backup_key) = (key(&keys, "hlavny-p384"), key(&keys, "zalozny-p384"));
        let second = key(&keys, "hlavny-slhdsa");
        assert_eq!(second, key(&keys, "zalozny-slhdsa"));
        let pair = |first| (first, second);

        // Tajný kľúč je v jedinom súbore, otvorí ho iba toto konto a v súbore ho nevidno.
        let files: Vec<_> = fs::read_dir(&secrets)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        let [secret] = &files[..] else {
            panic!("{files:?}");
        };
        let rights = zora_win::security::describe(&fs::File::open(secret).unwrap()).unwrap();
        assert!(
            rights.contains("D:P(A;;FA;;;") && rights.matches('(').count() == 1,
            "{rights}"
        );
        // Druhé spustenie nič nevytvorí a súbor nechá tak.
        let before = fs::read(secret).unwrap();
        run("vytvor-kluc.ps1", &main, "").unwrap();
        assert_eq!(fs::read_dir(&secrets).unwrap().count(), 1);
        assert!(fs::read(secret).unwrap() == before);

        // Iný kľúč pod tým istým názvom sa nenahradí bez súhlasu.
        let other_main = keys_file(pair(POINT), pair(backup_key));
        fs::write(&own_keys, &other_main).unwrap();
        refused(run("vytvor-kluc.ps1", &main, "ano\n"), "nenahradilo");
        assert_eq!(fs::read_to_string(&own_keys).unwrap(), other_main);
        run("vytvor-kluc.ps1", &main, "hlavny\n").unwrap();
        let again = fs::read_to_string(&own_keys).unwrap().replace('\r', "");
        assert_eq!(again, keys);

        let nothing = || !folder.join(LIST).exists() && !folder.join(SIGNATURE).exists();
        let clean = || {
            for name in [LIST, SIGNATURE] {
                fs::remove_file(folder.join(name)).unwrap();
            }
        };

        // Kto zapíše do repozitára, podstrčí svoj kľúč, hoci sa ním teraz nepodpisuje. Ani vývojová
        // a skúšobná zostava sa podpísať nedá.
        let foreign = keys_file(pair(main_key), (backup_key, OTHER));
        for (bad, word) in [
            (
                release(&keys_file(pair(main_key), pair(POINT))),
                "zaloznyvZora.exe",
            ),
            (
                release(&keys_file(pair(POINT), pair(backup_key))),
                "hlavnyvZora.exe",
            ),
            (release(&foreign), "zaloznyvZora.exe"),
            (program("9.8.7", "", SITE, &keys), "zostava"),
            (program("9.8.7", "v9.8.6", SITE, &keys), "zostava"),
            (
                program("9.8.7", "v9.8.7", "https://localhost/x", &keys),
                "zostava",
            ),
        ] {
            fs::write(folder.join("Zora.exe"), bad).unwrap();
            refused(sign(&main, "9.8.7\n"), word);
            assert!(nothing());
        }
        fs::write(folder.join("Zora.exe"), release(&keys)).unwrap();

        // Bez súhlasu nevznikne nič, bez súboru s druhým kľúčom tiež nie.
        for answer in ["\n", "ano\n", "9.8.6\n"] {
            sign(&main, answer).unwrap_err();
            assert!(nothing());
        }
        let hidden = secret.with_extension("inam");
        fs::rename(secret, &hidden).unwrap();
        refused(sign(&main, "9.8.7\n"), "obnova-klucov");
        assert!(nothing());
        fs::rename(&hidden, secret).unwrap();
        let start = Instant::now();
        sign(&main, "9.8.7\n").unwrap();
        let signing = start.elapsed();
        signed.changes_are_refused();
        refused(sign(&main, "9.8.7\n"), "odznova");

        // Nové vydanie musí prijať aj to posledné zverejnené.
        refused(verify(), "-Prve");
        let first = run("over-vydanie.ps1", &["-Prve"], "").unwrap();
        assert!(first.contains("V PORIADKU"), "{first}");
        let old = |version: &str, keys: &str| {
            let old = program(version, &format!("v{version}"), SITE, keys);
            fs::write(&old_program, old).unwrap();
        };
        for version in ["9.8.7", "9.10.0"] {
            old(version, &keys);
            verify().unwrap_err();
        }
        // Dvojicu, ktorá podpísala, predošlá nepozná vôbec alebo iba z polovice.
        for before in [pair(POINT), (main_key, OTHER)] {
            old("9.8.6", &keys_file(before, pair(backup_key)));
            refused(verify(), "neprijala");
        }
        refused(run("over-vydanie.ps1", &["-Prve"], ""), "-Prve");
        old("9.8.6", &keys_file(pair(main_key), pair(POINT)));
        let start = Instant::now();
        let text = verify().unwrap();
        let verified = start.elapsed();
        assert!(
            text.contains("V PORIADKU") && text.contains("9.8.6"),
            "{text}"
        );

        // Nezávislé overenie odmietne to isté čo ZORA, aj značku kódovania na začiatku.
        for name in ["Zora.exe", LIST, SIGNATURE] {
            let good = signed.read(name);
            for place in [good.len() / 3, good.len() - 5] {
                let mut bad = good.clone();
                bad[place] = if bad[place] == b'1' { b'2' } else { b'1' };
                fs::write(folder.join(name), bad).unwrap();
                let text = verify().unwrap_err();
                assert!(!text.contains("V PORIADKU"), "{name}: {text}");
            }
            if name != "Zora.exe" {
                let marked = [&b"\xef\xbb\xbf"[..], &good].concat();
                fs::write(folder.join(name), marked).unwrap();
                verify().unwrap_err();
                let (list, signature) = (signed.read(LIST), signed.read(SIGNATURE));
                assert!(signed.accept(&list, &signature).is_err(), "{name}");
            }
            fs::write(folder.join(name), good).unwrap();
        }
        by_own_calculation(program_shell, &signed);
        clean();

        // Záložná dvojica stačí sama.
        sign(&backup, "9.8.7\n").unwrap();
        signed.changes_are_refused();
        old("9.8.6", &keys_file(pair(POINT), pair(backup_key)));
        let text = verify().unwrap();
        assert!(text.contains("zalozny"), "{text}");
        clean();

        // Uniknutý súbor: záložná dvojica dostane nový druhý kľúč, hlavná ostane, ako bola.
        let new_second = ["-Ktory", "zalozny", "-Kde", "certifikat", "-NovySlhdsa"];
        refused(run("vytvor-kluc.ps1", &new_second, "\n"), "nenahradilo");
        assert_eq!(fs::read_dir(&secrets).unwrap().count(), 1);
        run("vytvor-kluc.ps1", &new_second, "zalozny\n").unwrap();
        let changed = fs::read_to_string(&own_keys).unwrap().replace('\r', "");
        assert_eq!(key(&changed, "hlavny-slhdsa"), second);
        assert_eq!(key(&changed, "zalozny-p384"), backup_key);
        assert_ne!(key(&changed, "zalozny-slhdsa"), second);
        assert_eq!(fs::read_dir(&secrets).unwrap().count(), 2);
        fs::write(folder.join("Zora.exe"), release(&changed)).unwrap();
        old("9.8.6", &keys);
        sign(&backup, "9.8.7\n").unwrap();
        refused(verify(), "neprijala");
        clean();
        sign(&main, "9.8.7\n").unwrap();
        verify().unwrap();
        clean();

        // Náhradné riešenie bez zariadenia: aj kľúč P-384 je v súbore.
        let in_file = ["-Ktory", "hlavny", "-Kde", "subor"];
        run("vytvor-kluc.ps1", &in_file, "\nhlavny\n").unwrap();
        let in_file_keys = fs::read_to_string(&own_keys).unwrap().replace('\r', "");
        assert_ne!(key(&in_file_keys, "hlavny-p384"), main_key);
        assert_eq!(fs::read_dir(&secrets).unwrap().count(), 3);
        fs::write(folder.join("Zora.exe"), release(&in_file_keys)).unwrap();
        sign(&in_file, "9.8.7\n").unwrap();
        fs::remove_file(&old_program).unwrap();
        run("over-vydanie.ps1", &["-Prve"], "").unwrap();
        clean();

        backup_and_new_computer(program_shell, &secrets, &own_keys);
        sign(&in_file, "9.8.7\n").unwrap();
        run("over-vydanie.ps1", &["-Prve"], "").unwrap();
        clean();

        fs::write(&own_keys, keys_file((POINT, OTHER), (OPPOSITE, OTHER))).unwrap();
        sign(&in_file, "9.8.7\n").unwrap_err();
        fs::remove_file(&own_keys).unwrap();
        verify().unwrap_err();
        sign(&backup, "9.8.7\n").unwrap_err();
        let times =
            format!("{program_shell}: prešlo, podpísanie {signing:.1?}, overenie {verified:.1?}");
        message("Podpis vydania", &times);

        // Vytiahnutý kľúč skript nezhodí, povie, čo s tým.
        fs::write(&own_keys, &keys).unwrap();
        fs::write(folder.join("Zora.exe"), release(&keys)).unwrap();
        shell("powershell", &["-Command", UNPLUG], "").unwrap();
        for (name, input) in [("vytvor-kluc.ps1", ""), ("podpis-vydanie.ps1", "9.8.7\n")] {
            refused(script(program_shell, name, &backup, input), "zasunut");
        }
        // Skripty priamo z repozitára nerobia nič.
        let path = repository().join("over-vydanie.ps1");
        let direct = shell(program_shell, &["-File", path.to_str().unwrap()], "");
        refused(direct, "ZORA-podpis");
    }
    shell("powershell", &["-Command", CLEAN], "").unwrap();
    fs::remove_dir_all(home()).unwrap();
}

/// Druhý výpočet v `over-vydanie.ps1` sa za bežných okolností k zlému podpisu nedostane, zastaví ho nástroj.
/// Tu sa skúša sám: nástroj nahradí taký, ktorý so všetkým súhlasí.
fn by_own_calculation(program_shell: &str, signed: &Signed<'_>) {
    let path = home().join("nastroje").join("over-vydanie.ps1");
    let text_before = fs::read_to_string(&path).unwrap();
    let tool = "$podpisal = SpustiNastroj 'over', $MojeKluce, $Zoznam, $SuborPodpisu";
    assert_eq!(text_before.matches(tool).count(), 1);
    fs::write(&path, text_before.replace(tool, "$podpisal = 'hlavny'")).unwrap();
    let verify = || script(program_shell, "over-vydanie.ps1", &[], "");
    let good = signed.read(SIGNATURE);
    let text = verify().unwrap();
    assert!(text.contains("V PORIADKU"), "{text}");
    // Začiatok a koniec podpisu P-384, potom náhoda, les, reťaz a cesta v strome prvej aj poslednej vrstvy.
    // Štyri znaky sú tri bajty druhého podpisu.
    let second = |byte: usize| 245 + byte / 3 * 4;
    for place in [
        45,
        236,
        second(0),
        second(21),
        second(2940),
        second(3600),
        second(7500),
        second(7850),
    ] {
        let mut bad = good.clone();
        bad[place] = if bad[place] == b'1' { b'2' } else { b'1' };
        fs::write(signed.folder.join(SIGNATURE), bad).unwrap();
        refused(verify(), "nezhodli");
    }
    fs::write(signed.folder.join(SIGNATURE), &good).unwrap();
    fs::write(&path, text_before).unwrap();
}

/// Záloha na iný disk, strata všetkých kľúčov v súboroch a ich obnova.
fn backup_and_new_computer(program_shell: &str, secrets: &Path, own_keys: &Path) {
    const PASSWORD: &str = "skusobne heslo zalohy";
    let run = |name, args: &[&str], input| script(program_shell, name, args, input);
    let usb = other_disk();
    let target = usb.to_str().unwrap();
    let twice = format!("{PASSWORD}\n{PASSWORD}\n");
    let secrets_text = secrets.to_str().unwrap();
    // Na ten istý disk, s krátkym heslom a s preklepom záloha nevznikne.
    let here = home();
    let same_disk = ["zaloha", secrets_text, here.to_str().unwrap()];
    refused(tool(&same_disk, &twice), "tomistomdisku");
    for input in [
        "kratke\nkratke\n",
        &format!("{PASSWORD}\n{PASSWORD}x\n"),
        "",
    ] {
        tool(&["zaloha", secrets_text, target], input).unwrap_err();
        assert_eq!(fs::read_dir(&usb).unwrap().count(), 0);
    }
    let text = run("zaloha-klucov.ps1", &["-Kam", target], &twice).unwrap();
    assert!(
        text.contains("zora-kluce-1.zaloha") && !text.contains(PASSWORD),
        "{text}"
    );
    let backup = usb.join("zora-kluce-1.zaloha");

    // Nový počítač: súbory s kľúčmi ani zoznam verejných kľúčov tu nie sú.
    let keys = fs::read(own_keys).unwrap();
    let old = secrets.with_file_name("kluce-stare");
    fs::rename(secrets, &old).unwrap();
    fs::remove_file(own_keys).unwrap();
    let args = ["-Subor", backup.to_str().unwrap()];
    refused(
        run("obnova-klucov.ps1", &args, "zle, ale dost dlhe\n"),
        "heslonie",
    );
    assert!(!own_keys.exists());
    let text = run("obnova-klucov.ps1", &args, &format!("{PASSWORD}\n")).unwrap();
    assert!(!text.contains(PASSWORD), "{text}");
    assert_eq!(fs::read(own_keys).unwrap(), keys);
    let names = |folder: &Path| {
        let files = fs::read_dir(folder).unwrap();
        let mut names: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(names(secrets), names(&old));
    fs::remove_dir_all(old).unwrap();
    fs::remove_dir_all(usb).unwrap();
}

/// Vlastník píše heslo do okna konzoly. Nesmie ho byť vidno a záloha musí vzniknúť.
#[test]
#[ignore = "otvára okno konzoly"]
fn password_is_not_shown_in_the_console() {
    permitted();
    let keys = std::env::temp_dir().join(format!("zora-konzola-{}", std::process::id()));
    tool(&["kluc", "slhdsa", keys.to_str().unwrap()], "").unwrap();
    let usb = other_disk();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/konzola.ps1");
    let args = [
        path.to_str().unwrap(),
        TOOL,
        keys.to_str().unwrap(),
        usb.to_str().unwrap(),
    ];
    let text = shell("pwsh", &[&["-File"], &args[..]].concat(), "").unwrap();
    assert!(text.contains("V PORIADKU"), "{text}");
    assert_eq!(fs::read_dir(&usb).unwrap().count(), 1);
    fs::remove_dir_all(usb).unwrap();
    fs::remove_dir_all(keys).unwrap();
}
