//! Kanál, ochrana súborov a overenie druhej strany na skutočnom Windows. Nastavenia nemenia.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Security::RevertToSelf;
use windows_sys::Win32::Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_IMPERSONATION};
use windows_sys::Win32::System::Pipes::{ImpersonateNamedPipeClient, PIPE_REJECT_REMOTE_CLIENTS};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use zora_core::system::SystemError;

use crate::files::{hold_file, hold_folder, lock_file, open_folder};
use crate::names::{computer_name, local_time};
use crate::pipe::{CLIENT_ACCESS, Pipe, Server, connect};
use crate::process::{self, Process};
use crate::security::{describe, local_app_data, random_key};
use crate::tests::{message, permitted};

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

fn open(key: &str, time: Duration) -> Result<Pipe, SystemError> {
    crate::pipe::open(key, time, SECURITY_IDENTIFICATION)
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
}

#[test]
fn held_program_cannot_be_replaced() {
    let folder = folder("drzanie");
    let program = folder.join("Vzor.exe");
    let other = folder.join("Iny.exe");
    fs::write(&program, "pravý").unwrap();
    let held = lock_file(&program).unwrap();
    assert!(fs::write(&program, "podvrh").is_err());
    assert!(OpenOptions::new().append(true).open(&program).is_err());
    assert!(fs::rename(&program, &other).is_err());
    assert!(fs::remove_file(&program).is_err());
    fs::write(&other, "podvrh").unwrap();
    assert!(fs::rename(&other, &program).is_err());
    assert_eq!(fs::read_to_string(&program).unwrap(), "pravý");
    drop(held);
    fs::rename(&other, &program).unwrap();

    let sddl = describe(&open_folder(&folder).unwrap()).unwrap();
    assert!(sddl.starts_with("O:") && sddl.contains("D:"), "{sddl}");
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn windows_tells_who_runs_the_program_and_where_data_belong() {
    let sid = process::account_sid().unwrap();
    assert!(sid.starts_with("S-1-5-"), "{sid}");
    process::rights().unwrap();
    assert!(process::is_on_own_desktop());
    process::is_administrator().unwrap();
    let path = local_app_data().unwrap();
    assert!(path.is_absolute() && path.is_dir(), "{}", path.display());
}

#[test]
fn server_learns_who_connected_but_cannot_act_for_them() {
    // Druhý prípad je ten istý pokus bez ochrany: dokazuje, že skúška rozdiel naozaj vidí.
    for (level, may_act) in [
        (SECURITY_IDENTIFICATION, false),
        (SECURITY_IMPERSONATION, true),
    ] {
        let key = random_key().unwrap();
        let server = Server::create(&key).unwrap();
        let mut client = crate::pipe::open(&key, TIME, level).unwrap();
        let mut server = server.accept(&process(std::process::id()), TIME).unwrap();
        client.write_all(&[1]).unwrap();
        server.read_exact(&mut [0]).unwrap();
        let program = std::env::current_exe().unwrap();
        // SAFETY: kanál je otvorený a je to jeho strana servera.
        let accepted = unsafe { ImpersonateNamedPipeClient(server.handle.as_raw_handle()) };
        let opened = fs::File::open(&program);
        // SAFETY: volanie nemá podmienky; vlákno sa vráti k vlastným právam.
        let reverted = unsafe { RevertToSelf() };
        assert_ne!((accepted, reverted), (0, 0));
        assert_ne!(reverted, 0);
        assert_eq!(accepted != 0 && opened.is_ok(), may_act, "{opened:?}");
    }
}

#[test]
#[ignore = "nič nemení, ale výsledok má byť vidno pri zmene na GitHube"]
fn remote_client_is_refused() {
    /// Tento počítač, ale cez sieťové služby.
    const THIS: &str = "localhost";
    let _one = permitted();
    let connect = |remote| {
        let key = random_key().unwrap();
        let _server = Server::new(&key, remote).unwrap();
        OpenOptions::new()
            .access_mode(CLIENT_ACCESS)
            .open(format!(r"\\{THIS}\pipe\zora-{key}"))
    };
    // Bez ochrany; dokazuje, že cesta cez sieťové služby na tomto stroji vôbec funguje.
    let (kind, text) = match connect(0) {
        Err(error) => (
            "warning",
            format!("NEOVERENÉ, cez localhost sa nedá pripojiť ani bez ochrany: {error}"),
        ),
        Ok(_) => {
            let error = connect(PIPE_REJECT_REMOTE_CLIENTS).expect_err("pripojil sa");
            ("notice", format!("odmietnutý: {error}"))
        }
    };
    message(kind, "Vzdialený klient kanála", &[text]);
}

#[test]
fn held_folder_cannot_be_swapped_for_a_link() {
    let folder = std::env::temp_dir().join(format!("zora-priecinok-{}", std::process::id()));
    let (logs, target) = (folder.join("logy"), folder.join("ciel"));
    fs::create_dir_all(&logs).unwrap();
    fs::create_dir(&target).unwrap();
    let held = hold_folder(&logs).unwrap();
    assert!(fs::rename(&logs, folder.join("inam")).is_err());
    assert!(fs::remove_dir(&logs).is_err());
    fs::write(logs.join("a.txt"), "súbor vzniknúť môže").unwrap();
    drop(held);
    fs::remove_dir_all(&logs).unwrap();

    // Odkaz na priečinok vie urobiť aj bežné konto; rozpozná sa, že to priečinok nie je.
    let link = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([&logs, &target])
        .output()
        .unwrap();
    assert!(link.status.success());
    let held = hold_folder(&logs).unwrap();
    assert!(!fs::symlink_metadata(&logs).unwrap().is_dir());
    drop(held);
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn held_file_cannot_be_swapped_and_a_link_stays_a_link() {
    let folder = std::env::temp_dir().join(format!("zora-subor-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let (file, link) = (folder.join("a.json"), folder.join("b.json"));
    fs::write(&file, "obsah").unwrap();
    let held = hold_file(&file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "obsah");
    assert!(fs::write(&file, "iné").is_err() && fs::remove_file(&file).is_err());
    assert!(fs::rename(&file, folder.join("c.json")).is_err());
    drop(held);
    // Odkaz na súbor smie urobiť iba správca alebo vývojársky režim.
    if std::os::windows::fs::symlink_file(&file, &link).is_ok() {
        let held = hold_file(&link).unwrap();
        assert!(held.metadata().unwrap().file_type().is_symlink());
        assert!(!fs::symlink_metadata(&link).unwrap().is_file());
        drop(held);
    } else {
        message(
            "warning",
            "Odkaz na súbor",
            &["NEOVERENÉ, nedá sa založiť".to_owned()],
        );
    }
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn time_and_name_agree_with_windows() {
    let name = std::env::var("COMPUTERNAME").unwrap();
    assert_eq!(computer_name().unwrap(), name);
    let year = local_time(1_800_000_000_000).unwrap();
    assert_eq!((year[0], year[1]), (2027, 1), "{year:?}");
    assert!(local_time(u64::MAX).is_err());
}
