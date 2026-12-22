//! Kanál, ochrana súborov a overenie druhej strany na skutočnom Windows. Nastavenia nemenia.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Security::Authorization::SE_KERNEL_OBJECT;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use zora_core::system::SystemError;

use crate::files::{is_link, open_file, open_folder};
use crate::pipe::{Pipe, Server, connect, open};
use crate::process::{self, Process};
use crate::security::{KnownFolder, describe, describe_object, known_folder, random_key};

const TIME: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(300);

fn process(id: u32) -> Process {
    // SAFETY: volanie nemá podmienky, na neznáme číslo odpovie chybou.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            id,
        )
    };
    assert!(!handle.is_null());
    // SAFETY: proces je práve otvorený a patrí iba tejto hodnote.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    Process { handle, id }
}

/// Iný program, ktorý beží, kým mu niekto nezatvorí vstup.
fn stranger() -> Child {
    Command::new("cmd")
        .args(["/d", "/c", "pause"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

/// Obe strany kanála v tomto procese.
fn pair() -> (Pipe, Pipe) {
    let key = random_key().unwrap();
    let server = Server::create(&key).unwrap();
    let client = open(&key, TIME).unwrap();
    let server = server.accept(&process(std::process::id()), TIME).unwrap();
    (server, client)
}

/// Prázdny priečinok iba pre jednu skúšku.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("zora-win-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn data_go_both_ways_and_every_wait_ends() {
    let (mut server, mut client) = pair();
    // Viac, než sa zmestí do vyrovnávacej pamäte kanála.
    let data: Vec<u8> = (0..300_000_u32).map(|i| (i % 251) as u8).collect();
    let copy = data.clone();
    let other = thread::spawn(move || {
        client.set_limit(TIME);
        let mut received = vec![0; copy.len()];
        client.read_exact(&mut received).unwrap();
        assert_eq!(received, copy);
        client.write_all(&received).unwrap();
        client
    });
    server.set_limit(TIME);
    server.write_all(&data).unwrap();
    let mut received = vec![0; data.len()];
    server.read_exact(&mut received).unwrap();
    assert_eq!(received, data);
    let mut client = other.join().unwrap();

    // Nikto nič neposiela.
    let begin = Instant::now();
    client.set_limit(SHORT);
    let error = client.read(&mut [0; 8]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    // Nikto nečíta: raz sa kanál naplní a zápis musí skončiť.
    server.set_limit(SHORT);
    let error = server.write_all(&vec![7; 10_000_000]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(begin.elapsed() < Duration::from_secs(5));
    // Zrušené čítanie nič nezjedlo a kanál slúži ďalej.
    client.set_limit(TIME);
    server.set_limit(TIME);
    server.write_all(&[7]).unwrap();
    let mut byte = [0];
    client.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [7]);

    drop(client);
    assert!(server.write_all(&[1]).is_err());
    assert_eq!(server.read(&mut byte).unwrap(), 0);
}

#[test]
fn only_the_expected_process_gets_through() {
    let mut child = stranger();
    let key = random_key().unwrap();
    let server = Server::create(&key).unwrap();
    let expected = process(child.id());
    let intruder = {
        let key = key.clone();
        thread::spawn(move || {
            let mut rejected = 0;
            while let Ok(mut pipe) = open(&key, SHORT) {
                pipe.set_limit(TIME);
                // Odpojenie sa prejaví ako koniec údajov alebo chyba, nikdy ako údaje.
                assert!(matches!(pipe.read(&mut [0; 8]), Ok(0) | Err(_)));
                rejected += 1;
            }
            rejected
        })
    };
    let begin = Instant::now();
    let error = server
        .accept(&expected, Duration::from_secs(2))
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(begin.elapsed() < Duration::from_secs(10));
    assert!(intruder.join().unwrap() > 0);

    // Keď očakávaný proces skončí, nečaká sa do konca limitu.
    let server = Server::create(&random_key().unwrap()).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let begin = Instant::now();
    let error = server.accept(&expected, TIME).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::ConnectionAborted);
    assert!(begin.elapsed() < Duration::from_secs(5));
}

#[test]
fn name_can_be_taken_only_once_and_only_by_a_valid_key() {
    let key = random_key().unwrap();
    assert_ne!(key, random_key().unwrap());
    let first = Server::create(&key).unwrap();
    assert_eq!(Server::create(&key).unwrap_err(), SystemError::Denied);
    drop(first);
    Server::create(&key).unwrap();

    let (upper, long) = (key.to_uppercase(), format!("{key}0"));
    let path = format!(r"..\{}", &key[3..]);
    for bad in [
        "",
        "zora",
        &upper,
        &long,
        &path,
        &"/".repeat(64),
        &"ž".repeat(32),
    ] {
        assert!(Server::create(bad).is_err(), "{bad}");
        assert!(open(bad, TIME).is_err(), "{bad}");
    }
}

#[test]
fn helper_refuses_a_server_that_did_not_start_it() {
    let key = random_key().unwrap();
    let _server = Server::create(&key).unwrap();
    let error = connect(&key, TIME).unwrap_err().to_string();
    assert!(error.contains("ktorý túto časť spustil"), "{error}");

    assert_eq!(process::is_same_program(std::process::id()), Ok(true));
    let mut child = stranger();
    assert_eq!(process::is_same_program(child.id()), Ok(false));
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn administrators_may_only_identify_this_process() {
    process::let_administrators_identify().unwrap();
    // SAFETY: volanie nemá podmienky; vracia stálu značku tohto programu, nezatvára sa.
    let this = unsafe { GetCurrentProcess() };
    let sddl = describe_object(this, SE_KERNEL_OBJECT).unwrap();
    assert!(sddl.contains("(A;;0x1000;;;BA)"), "{sddl}");
    assert_eq!(sddl.matches("(A;").count(), 3, "{sddl}");
    assert_eq!(process::is_same_program(std::process::id()), Ok(true));
}

#[test]
fn held_file_and_folder_cannot_be_replaced() {
    let folder = folder("drzanie");
    let program = folder.join("Vzor.exe");
    let other = folder.join("Iny.exe");
    fs::write(&program, "pravý").unwrap();
    let held = open_file(&program).unwrap();
    assert!(fs::write(&program, "podvrh").is_err());
    assert!(OpenOptions::new().append(true).open(&program).is_err());
    assert!(fs::rename(&program, &other).is_err());
    assert!(fs::remove_file(&program).is_err());
    fs::write(&other, "podvrh").unwrap();
    assert!(fs::rename(&other, &program).is_err());
    assert_eq!(fs::read_to_string(&program).unwrap(), "pravý");
    drop(held);
    fs::rename(&other, &program).unwrap();

    let inside = folder.join("zaznamy");
    fs::create_dir(&inside).unwrap();
    let held = open_folder(&inside).unwrap();
    assert!(fs::rename(&inside, folder.join("ine")).is_err());
    assert!(fs::remove_dir(&inside).is_err());
    fs::write(inside.join("1.json"), "").unwrap();
    drop(held);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn link_is_recognised_instead_of_followed() {
    let folder = folder("odkaz");
    let (target, link) = (folder.join("ciel"), folder.join("odkaz"));
    fs::create_dir(&target).unwrap();
    let made = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .args([&link, &target])
        .output()
        .unwrap();
    assert!(made.status.success());
    assert!(is_link(&open_folder(&link).unwrap()).unwrap());
    assert!(!is_link(&open_folder(&target).unwrap()).unwrap());
    let sddl = describe(&open_folder(&target).unwrap()).unwrap();
    assert!(sddl.starts_with("O:") && sddl.contains("D:"), "{sddl}");
    fs::remove_dir(&link).unwrap();
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn windows_tells_who_runs_the_program_and_where_data_belong() {
    let sid = process::account_sid().unwrap();
    assert!(sid.starts_with("S-1-5-"), "{sid}");
    process::rights().unwrap();
    process::is_administrator().unwrap();
    for id in [KnownFolder::ProgramData, KnownFolder::LocalAppData] {
        let path = known_folder(id).unwrap();
        assert!(path.is_absolute() && path.is_dir(), "{}", path.display());
    }
}
