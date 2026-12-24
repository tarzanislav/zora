//! Odtlačok, chránený priečinok, spustenie a záznam o programoch na skutočnom Windows. Celú cestu
//! s inštalátorom skúša `crates/zora-cli/tests/programy.ps1`.

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::Security::SE_BACKUP_NAME;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX86,
    FOLDERID_Public,
};
use zora_core::catalog::Hive;
use zora_core::programs::Identity;

use crate::files::free_space;
use crate::hash::sha256;
use crate::installed::{entry, find};
use crate::launch::{replace_environment, run};
use crate::privilege::Privilege;
use crate::process::system_folder;
use crate::records::{ComputerRecords, ProgramRecords};
use crate::registry::Key;
use crate::security::{describe, known_folder};
use crate::tests::permitted;
use crate::vault::{Turn, Vault, program_files, program_files_32};

const LIMIT: Duration = Duration::from_secs(30);

#[test]
fn hash_matches_the_standard() {
    for (content, expected) in [
        (
            &b""[..],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        // Milión písmen „a“ je viac, než sa číta naraz.
        (
            &vec![b'a'; 1_000_000],
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
    ] {
        assert_eq!(sha256(content).unwrap(), expected);
    }
}

/// Značka, podľa ktorej skúška spozná, že beží v sebe samej s podvrhnutými premennými.
const FOOLED: &str = "ZORA_PODVRHNUTE_PREMENNE";

#[test]
fn program_folders_do_not_come_from_the_environment() {
    let targets = || [program_files().unwrap(), program_files_32().unwrap()];
    // Tieto Windows skladá aj z premenných, platia až po ich výmene.
    let others = || {
        [
            &FOLDERID_ProgramFilesCommon,
            &FOLDERID_ProgramFilesCommonX86,
            &FOLDERID_ProgramData,
            &FOLDERID_Public,
        ]
        .map(|id| known_folder(id).unwrap())
    };
    if std::env::var_os(FOOLED).is_some() {
        let before = targets();
        // Takto si skrytá časť premenné konta vymení za vlastné.
        replace_environment().unwrap();
        for folder in before.into_iter().chain(others()) {
            println!("PRIECINOK {}", folder.display());
        }
        for (name, value) in std::env::vars() {
            println!("PREMENNA {name}={value}");
        }
        return;
    }
    let right: Vec<PathBuf> = targets().into_iter().chain(others()).collect();
    assert!(right.iter().all(|folder| folder.is_dir()) && right[0] != right[1]);
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::programs::program_folders_do_not_come_from_the_environment",
        ])
        .arg("--nocapture")
        .env(FOOLED, "1")
        .envs(
            [
                "ProgramFiles",
                "ProgramFiles(x86)",
                "ProgramW6432",
                "SystemDrive",
                "SystemRoot",
            ]
            .map(|name| (name, r"C:\Users\Public")),
        )
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let after = |mark: &str| -> Vec<String> {
        let lines = text.lines().filter_map(|line| line.split_once(mark));
        lines.map(|(_, rest)| rest.trim().to_owned()).collect()
    };
    let seen: Vec<PathBuf> = after("PRIECINOK ").into_iter().map(Into::into).collect();
    assert_eq!(seen, right, "{text}");
    let variables = after("PREMENNA ");
    let system = system_folder().unwrap();
    let windows = system.parent().unwrap().display();
    assert_eq!(variables.len(), 23, "{text}");
    for expected in [
        format!("SystemRoot={windows}"),
        format!("windir={windows}"),
        format!("TEMP={}", system.display()),
    ] {
        assert!(variables.contains(&expected), "{expected}: {text}");
    }
}

#[test]
fn installed_program_is_found_with_its_version() {
    // Edge je súčasťou Windows a zapisuje sa do zoznamu 32-bitových programov.
    let edge = Identity {
        key: None,
        upgrade_code: None,
        name: "Microsoft Edge".to_owned(),
    };
    let found = find(&edge, true).unwrap().expect("Edge");
    let place = found.entry.clone().unwrap();
    assert!(place.wow64 && found.version.is_some());
    assert_eq!(entry(&place).unwrap(), Some(found));
    let missing = Identity {
        key: Some("ZoraNeexistuje".to_owned()),
        upgrade_code: Some("{0A1B2C3D-0000-1111-2222-333344446666}".to_owned()),
        name: "ZORA, ktorá neexistuje".to_owned(),
    };
    assert_eq!(find(&missing, true), Ok(None));
    assert!(free_space(&std::env::temp_dir()).unwrap() > 0);
}

/// Čo z chránených priečinkov ZORY v `Program Files` je.
fn vaults() -> Vec<PathBuf> {
    let all = fs::read_dir(program_files().unwrap()).unwrap().flatten();
    let ours = all.filter(|file| file.file_name().to_string_lossy().starts_with("Zora"));
    ours.map(|file| file.path()).collect()
}

#[test]
#[ignore = "zakladá priečinky v Program Files"]
fn vault_is_closed_to_others_and_disappears() {
    let _permitted = permitted();
    let refused = |why: &str| Turn::take().expect_err(why).to_string();
    let turn = Turn::take().unwrap();
    assert!(refused("inštaluje iná ZORA").contains("iná ZORA"));
    let mut vault = Vault::create().unwrap();
    let folder = vault.folder().to_owned();
    let access = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
    let seen = describe(&crate::files::open_folder(&folder).unwrap()).unwrap();
    // Skupinu `describe` nečíta.
    assert_eq!(seen, access.replace("G:BA", ""));
    assert!(vault.write(b"x").is_err() && vault.seal().is_err());

    vault.create_file("subor.exe").unwrap();
    assert!(vault.create_file("subor.exe").is_err());
    vault.write(b"ab").unwrap();
    vault.write(b"c").unwrap();
    let path = vault.file().unwrap().to_owned();
    // Kým sa zapisuje, súbor neprečíta ani správca.
    assert!(File::open(&path).is_err());
    let hash = vault.seal().unwrap();
    assert!(hash.starts_with("ba7816bf"), "{hash}");
    // Overený súbor nezmení, nenahradí ani nezmaže ani správca.
    assert_eq!(fs::read(&path).unwrap(), b"abc");
    assert!(OpenOptions::new().write(true).open(&path).is_err());
    assert!(OpenOptions::new().append(true).open(&path).is_err());
    assert!(fs::rename(&path, folder.join("iny.exe")).is_err());
    assert!(fs::remove_file(&path).is_err());
    assert!(fs::rename(&folder, folder.with_extension("x")).is_err());
    assert!(
        describe(&File::open(&path).unwrap())
            .unwrap()
            .contains("(A;ID;FA;;;BA)")
    );

    // Kým je v priečinku z minula čokoľvek otvorené, nezmaže sa z neho nič a ďalší sa nezačne.
    drop(turn);
    fs::write(folder.join("a.tmp"), "docasny").unwrap();
    assert!(refused("otvorený súbor").contains("ešte neskončil"));
    assert!(folder.join("a.tmp").is_file() && path.is_file());
    // To isté, keď v ňom program iba pracuje a žiadny súbor nedrží.
    vault.keep();
    drop(vault);
    let mut child = Command::new(system_folder().unwrap().join("ping.exe"))
        .args(["-n", "60", "127.0.0.1"])
        .current_dir(&folder)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // Priečinok si program otvorí až po štarte.
    std::thread::sleep(Duration::from_secs(1));
    assert!(refused("pracovný priečinok").contains("ešte neskončil"));
    assert!(folder.join("a.tmp").is_file() && path.is_file());
    child.kill().unwrap();
    child.wait().unwrap();
    // Potom ho ďalší beh uprace, cudzí priečinok s podobným názvom nie.
    let foreign = program_files().unwrap().join("Zora-cudzi");
    fs::create_dir(&foreign).unwrap();
    drop(Turn::take().unwrap());
    assert!(!folder.exists() && foreign.is_dir());
    let left = Vault::create().unwrap();
    let left_folder = left.folder().to_owned();
    fs::create_dir_all(left_folder.join(r"docasne\hlbsie")).unwrap();
    fs::write(left_folder.join(r"docasne\hlbsie\x"), "x").unwrap();
    // Odkaz na iný priečinok, ktorý sa nesmie čítať, a veci iba na čítanie: také si v novom profile
    // zakladá sám Windows, keď ich inštalátor potrebuje.
    fs::write(foreign.join("cudzie.txt"), "x").unwrap();
    let link = left_folder.join(r"docasne\Content.IE5");
    let system = |program: &str, args: &[&str], paths: &[&PathBuf], rest: &[&str]| {
        let mut command = Command::new(system_folder().unwrap().join(program));
        let output = command.args(args).args(paths).args(rest).output().unwrap();
        assert!(output.status.success(), "{program}: {output:?}");
    };
    let mklink = ["/d", "/c", "mklink", "/J"];
    system("cmd.exe", &mklink, &[&link, &foreign], &[]);
    let deny = ["/deny", "*S-1-1-0:(RD)", "/L"];
    system("icacls.exe", &[], &[&link], &deny);
    for read_only in [r"docasne\hlbsie", r"docasne\hlbsie\x"] {
        let path = left_folder.join(read_only);
        let mut attributes = fs::metadata(&path).unwrap().permissions();
        attributes.set_readonly(true);
        fs::set_permissions(&path, attributes).unwrap();
    }
    // Kontrola skúšky: samotný odkaz neprečíta ani správca. Skúšky na GitHube spúšťa bash, a ten zapína
    // právo na zálohovanie, ktoré sa na zákaz nepozerá; skrytá časť ho zapnuté nemá.
    let _backup = Privilege::set(SE_BACKUP_NAME, 0).unwrap();
    let mut itself = OpenOptions::new();
    let itself = itself.access_mode(FILE_LIST_DIRECTORY);
    let itself = itself.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    assert!(itself.open(&link).is_err());
    drop(left);
    assert!(!left_folder.exists());
    fs::remove_file(foreign.join("cudzie.txt")).expect("zmazalo sa aj to, čo je za odkazom");
    fs::remove_dir(foreign).unwrap();
}

/// Spustí príkaz `cmd` v chránenom priečinku.
fn command(vault: &Vault, text: &str, limit: Duration, rest: Option<Duration>) -> Option<u32> {
    let cmd = system_folder().unwrap().join("cmd.exe");
    let line = format!(r#""{}" /d /c {text}"#, cmd.display());
    run(&cmd, &line, vault.folder(), limit, rest).unwrap()
}

#[test]
#[ignore = "zakladá priečinky v Program Files"]
fn launched_program_has_own_environment_and_leaves_nothing_running() {
    let _permitted = permitted();
    let vault = Vault::create().unwrap();
    let folder = vault.folder().to_owned();
    let some = Some(Duration::from_secs(1));
    assert_eq!(command(&vault, "exit 3010", LIMIT, some), Some(3010));
    assert_eq!(command(&vault, "set > premenne.txt", LIMIT, some), Some(0));
    let text = fs::read_to_string(folder.join("premenne.txt")).unwrap();
    let own = folder.display().to_string();
    for name in ["TEMP", "TMP", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        assert!(
            text.contains(&format!("{name}={own}\r\n")),
            "{name}: {text}"
        );
    }
    // Z prostredia tejto skúšky sa neprevzalo nič.
    let user = std::env::var("USERNAME").unwrap();
    assert!(
        !text.contains(r"C:\Users\") || text.contains(r"PUBLIC=C:\Users\Public"),
        "{text}"
    );
    assert!(
        !text.contains(&format!("={user}\r\n")) && !text.contains("CARGO"),
        "{text}"
    );
    assert!(text.lines().count() < 30, "{text}");

    // Potomok, ktorý by bežal ďalej, sa ukončí; koľko dostal, toľko sa čakalo.
    let long = r#"start "" /b %SystemRoot%\System32\ping.exe -n 60 127.0.0.1 >nul"#;
    let begin = Instant::now();
    assert_eq!(command(&vault, long, LIMIT, some), Some(0));
    assert!(begin.elapsed() < Duration::from_secs(10));
    // Bez toho sa naň čaká a po limite sa neukončí.
    let short = r#"start "" /b %SystemRoot%\System32\ping.exe -n 4 127.0.0.1 >nul"#;
    let begin = Instant::now();
    assert_eq!(command(&vault, short, LIMIT, None), Some(0));
    assert!(begin.elapsed() > Duration::from_secs(2));
    let limit = Duration::from_secs(1);
    assert_eq!(command(&vault, short, limit, None), None);
    assert_eq!(
        command(
            &vault,
            "%SystemRoot%\\System32\\ping.exe -n 4 127.0.0.1 >nul",
            limit,
            some
        ),
        None
    );
    std::thread::sleep(Duration::from_secs(4));
    drop(vault);
    assert!(!folder.exists());
    assert!(vaults().iter().all(|path| *path != folder));
}

#[test]
#[ignore = "mení register"]
fn program_records_are_apart_from_settings() {
    let _permitted = permitted();
    let records = ProgramRecords {
        key: r"SOFTWARE\ZoraSkuska\Programy",
    };
    assert_eq!(records.all(), Ok(Vec::new()));
    records.write("program.b", Some("{b}")).unwrap();
    records.write("program.a", Some("{a}")).unwrap();
    records.write("program.a", Some("{c}")).unwrap();
    let pair = |id: &str, text: &str| (id.to_owned(), text.to_owned());
    let mut all = records.all().unwrap();
    all.sort();
    assert_eq!(all, [pair("program.a", "{c}"), pair("program.b", "{b}")]);
    assert!(records.write(r"a\b", Some("x")).is_err());
    records.write("program.a", None).unwrap();
    records.write("program.b", None).unwrap();
    assert_eq!(records.all(), Ok(Vec::new()));
    assert_eq!(Key::exists(Hive::LocalMachine, records.key), Ok(false));
    let computer = ComputerRecords {
        key: r"SOFTWARE\ZoraSkuska",
    };
    assert_eq!(computer.newest_list(), Ok(0));
    computer.remember_list(7).unwrap();
    assert_eq!(computer.newest_list(), Ok(7));
    crate::registry::delete_key(Hive::LocalMachine, r"SOFTWARE\ZoraSkuska").unwrap();
}
