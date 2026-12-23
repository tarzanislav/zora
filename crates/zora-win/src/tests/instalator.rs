//! Skúšobný inštalátor pre `crates/zora-cli/tests/programy.ps1`. Zostavuje sa iba v kontrole na
//! jednorazovom stroji (`rustc`, bez knižníc), do ZORY nepatrí.
//!
//! Správa sa ako bežné inštalátory: tichý je s `/S`, cieľ berie z `/D=` a bez neho z registra konta,
//! pomocnú knižnicu hľadá v TEMP a jeho odinštalátor prácu odovzdá vlastnej kópii. Navyše vedľa
//! programu zapíše, v akom prostredí bežal.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;
use std::{env, fs};

const LIST: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
/// Kam si inštalátor pri minulej inštalácii zapísal cieľ. Zmeniť to vie každý program konta.
const OLD_TARGET: &str = r"HKCU\Software\ZoraSkuska";
const LIBRARY: &str = "zora-skuska-pomoc.dll";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetCurrentThreadId() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetThreadDesktop(thread: u32) -> *mut c_void;
    fn GetUserObjectInformationW(
        object: *mut c_void,
        kind: i32,
        data: *mut u16,
        size: u32,
        needed: *mut u32,
    ) -> i32;
}

fn main() {
    let line = env::args().skip(1).collect::<Vec<_>>().join(" ");
    let own = env::current_exe().unwrap();
    let value = |name: &str| {
        let rest = line.split_once(name)?.1;
        rest.split(' ').next()?.parse::<u64>().ok()
    };
    if let Some(folder) = line.strip_prefix("--dokonci ") {
        sleep(Duration::from_secs(3));
        fs::remove_dir_all(folder).unwrap();
        let name = Path::new(folder).file_name().unwrap().to_string_lossy();
        reg(&["delete", &format!(r"{LIST}\{name}"), "/f"]);
        return;
    }
    if line == "--spi" {
        sleep(Duration::from_secs(600));
        return;
    }
    assert!(line.contains("/S"), "bez /S by ukázal okno");
    if own.file_stem().unwrap() == "uninstall" {
        let copy = env::temp_dir().join("zora-skuska-un.exe");
        fs::copy(&own, &copy).unwrap();
        let folder = own.parent().unwrap();
        // Bez čakania, ako odinštalátory Nullsoft.
        Command::new(copy)
            .arg("--dokonci")
            .arg(folder)
            .current_dir(env::temp_dir())
            .spawn()
            .unwrap();
        return;
    }
    let target = match line.split_once("/D=") {
        Some((_, target)) => target.to_owned(),
        None => old_target(),
    };
    install(&own, Path::new(&target), &line);
    if let Some(seconds) = value("/CAKAJ=") {
        sleep(Duration::from_secs(seconds));
    }
    if line.contains("/NEHLAS") {
        let name = Path::new(&target).file_name().unwrap().to_string_lossy();
        reg(&["delete", &format!(r"{LIST}\{name}"), "/f"]);
    }
    if line.contains("/POTOMOK") {
        Command::new(Path::new(&target).join("program.exe"))
            .arg("--spi")
            .spawn()
            .unwrap();
    }
    std::process::exit(value("/KOD=").unwrap_or(0) as i32);
}

fn install(own: &Path, target: &Path, line: &str) {
    let mut report = vec![
        format!("riadok={line}"),
        format!("subor={}", own.display()),
        format!("priecinok={}", env::current_dir().unwrap().display()),
        format!("plocha={}", desktop()),
    ];
    let beside = fs::read_dir(own.parent().unwrap()).unwrap();
    let beside: Vec<_> = beside
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    report.push(format!("vedla={}", beside.join("|")));
    let library = env::temp_dir().join(LIBRARY);
    let loaded = library.exists() && load(&library);
    report.push(format!("kniznica={loaded}"));
    report.extend(env::vars().map(|(name, value)| format!("env {name}={value}")));

    fs::create_dir_all(target).unwrap();
    for name in ["program.exe", "uninstall.exe"] {
        fs::copy(own, target.join(name)).unwrap();
    }
    fs::write(target.join("sprava.txt"), report.join("\r\n")).unwrap();
    let name = target.file_name().unwrap().to_string_lossy();
    let key = format!(r"{LIST}\{name}");
    let uninstall = target.join("uninstall.exe").display().to_string();
    for (value, data) in [
        ("DisplayName", format!("{name} 1.0")),
        ("DisplayVersion", "1.0".to_owned()),
        ("UninstallString", format!("\"{uninstall}\"")),
    ] {
        reg(&["add", &key, "/v", value, "/d", &data, "/f"]);
    }
}

/// Spustí `reg.exe` zo systémového priečinka a vráti jeho výstup.
fn reg(args: &[&str]) -> String {
    let system = PathBuf::from(env::var("SystemRoot").unwrap()).join("System32");
    let output = Command::new(system.join("reg.exe"))
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "reg {args:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn old_target() -> String {
    let text = reg(&["query", OLD_TARGET, "/v", "Path"]);
    text.split_once("REG_SZ").unwrap().1.trim().to_owned()
}

fn wide(path: &Path) -> Vec<u16> {
    path.to_str().unwrap().encode_utf16().chain([0]).collect()
}

fn load(path: &Path) -> bool {
    // SAFETY: cesta je ukončená nulou.
    !unsafe { LoadLibraryW(wide(path).as_ptr()) }.is_null()
}

fn desktop() -> String {
    let (mut name, mut size) = ([0_u16; 256], 0);
    // SAFETY: volania nemajú podmienky, vracajú plochu tohto vlákna.
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
    // SAFETY: `name` je miesto na výsledok a jeho dĺžka v bajtoch je skutočná; 2 je názov.
    unsafe { GetUserObjectInformationW(desktop, 2, name.as_mut_ptr(), 512, &mut size) };
    let length = name.iter().position(|unit| *unit == 0).unwrap_or(0);
    String::from_utf16_lossy(&name[..length])
}
