//! Sieťový disk na skutočnom Windows. Serverom je ten istý počítač: skúška z neho dá do siete
//! adresár a založí dve dočasné kontá, jedno s náhodným heslom a jedno bez hesla.

use std::fs;
use std::net::UdpSocket;
use std::net::UdpSocket;

use windows_sys::Win32::NetworkManagement::WNet::CONNECT_TEMPORARY;
use zora_core::catalog::Hive;
use zora_core::drive::{
    Connection, Drive, Letter, Login, Password, Server, SharePath, User, free_letters,
};
use zora_core::secret::Secret;
use zora_core::state::{Place, State};
use zora_core::system::System;

use super::{ThisComputer, found, message, permitted, powershell};
use crate::drive::{cancel, connect as connect_once};
use crate::security::random_key;
use crate::{Connector, registry};

const USER: &str = "zora-konto";
const BARE: &str = "zora-bez-hesla";
const SHARE: &str = r"zora-adresar\pod priečinok";

/// Premenná, ktorou sa heslo dočasného konta dostane do PowerShellu, aby nebolo v príkaze.
const VARIABLE: &str = "ZORA_SKUSKA_HESLO";

const PREPARE: &str = r#"
$ErrorActionPreference = 'Stop'
$folder = "$env:SystemDrive\zora-server"
New-Item -ItemType Directory $folder, "$folder\pod priečinok" | Out-Null
New-LocalUser zora-konto -Password (ConvertTo-SecureString $env:ZORA_SKUSKA_HESLO -AsPlainText -Force) | Out-Null
$policy = "$folder\politika.inf"
secedit /export /cfg $policy | Out-Null
(Get-Content $policy) -replace '^(PasswordComplexity|MinimumPasswordLength) = \d+', '$1 = 0' | Set-Content $policy -Encoding unicode
secedit /configure /db "$folder\politika.sdb" /cfg $policy /areas SECURITYPOLICY | Out-Null
cmd /c 'net user zora-bez-hesla "" /add' | Out-Null
Start-Service LanmanServer
New-SmbShare zora-adresar $folder -FullAccess Everyone | Out-Null
New-SmbShare zora-druhy $folder -FullAccess Everyone | Out-Null
New-SmbShare zora-zakaz $folder -FullAccess SYSTEM | Out-Null
icacls $folder /grant 'zora-konto:(OI)(CI)F' 'zora-bez-hesla:(OI)(CI)F' | Out-Null
"#;
const CLEAN: &str = r"
Get-SmbShare zora-* | Remove-SmbShare -Force
foreach ($konto in 'zora-konto', 'zora-bez-hesla') { net user $konto /delete | Out-Null }
Remove-Item $env:SystemDrive\zora-server -Recurse -Force
Set-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\Lsa LimitBlankPasswordUse 1
exit 0
";

struct Bench(String);

impl Bench {
    fn new() -> Self {
        let bench = Self(format!("{}aA1", &random_key().unwrap()[..10]));
        // SAFETY: skúšky, ktoré menia počítač, bežia po jednej a iné vlákno prostredie nečíta.
        unsafe { std::env::set_var(VARIABLE, &bench.0) };
        powershell(&["-Command", PREPARE]);
        bench
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // SAFETY: ako vyššie.
        unsafe { std::env::remove_var(VARIABLE) };
        powershell(&["-Command", CLEAN]);
    }
}

fn target(letter: Letter, server: &str, share: &str, user: &str) -> Drive {
    let user = User::try_from(user.to_owned());
    Drive {
        letter,
        path: SharePath::try_from([r"\\", server, r"\", share].concat()).unwrap(),
        user: Some(user.unwrap()),
        password: Password::Typed,
    }
}

fn places(drive: &Drive) -> [Place; 2] {
    let server = Place::NetworkLogin(drive.path.server());
    [server, Place::NetworkDrive(drive.letter)]
}

/// Oba kroky tak, ako ich robí jadro.
fn connect(drive: &Drive, password: &str) -> Result<(), String> {
    let mut system = Connector::new(drive.clone(), Secret::new(password).unwrap());
    let [login, disk] = places(drive);
    let user = drive.user.clone().unwrap();
    let remembered = State::NetworkLogin(Some(Login {
        user,
        by_zora: true,
    }));
    let connected = State::NetworkDrive(Some(Connection {
        path: drive.path.clone(),
        remembered: true,
    }));
    let failed = |error: zora_core::system::SystemError| error.to_string();
    system.write(&login, &remembered).map_err(failed)?;
    assert_eq!(found(&login), remembered);
    system.write(&disk, &connected).map_err(failed)?;
    assert_eq!(found(&disk), connected);
    // Heslo sa použije raz, druhýkrát ho už nemá.
    assert!(system.write(&login, &remembered).is_err());
    Ok(())
}

#[track_caller]
fn nothing_left(drive: &Drive) {
    let [login, disk] = places(drive);
    assert_eq!(found(&login), State::NetworkLogin(None));
    assert_eq!(found(&disk), State::NetworkDrive(None));
}

fn disconnect(drive: &Drive) -> Result<(), String> {
    let [login, disk] = places(drive);
    for (place, nothing) in [
        (disk, State::NetworkDrive(None)),
        (login, State::NetworkLogin(None)),
    ] {
        let done = ThisComputer.write(&place, &nothing);
        done.map_err(|error| error.to_string())?;
        assert_eq!(found(&place), nothing);
    }
    Ok(())
}

/// K serveru už vedie spojenie pod tým istým menom: so zadaným heslom, alebo také, aké Windows vytvorí
/// sám pod prihláseným kontom, napríklad keď človek otvorí server v Prieskumníkovi. Zlé heslo musí
/// ZORA odmietnuť vždy a správne prijať. Čo na zlé heslo povie samotný Windows, ukáže správa.
fn password_beside_a_connection(bench: &Bench, letter: Letter) {
    const WRONG: &str = "zle-heslo";
    // Vlastná adresa v sieti je pre Windows iný server než 127.0.0.1. Nič sa pritom neposiela.
    let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.connect("192.0.2.1:9").unwrap();
    let own = socket.local_addr().unwrap().ip().to_string();
    let logged_in = crate::process::user_name().unwrap();
    let typed = target(letter, "127.0.0.1", SHARE, USER);
    let other = target(letter, "127.0.0.1", r"zora-druhy\pod priečinok", USER);
    let same = target(letter, &own, SHARE, &logged_in);

    let share = |drive: &Drive| {
        let parts: Vec<&str> = drive.path.parts().take(2).collect();
        format!(r"\\{}", parts.join(r"\"))
    };
    let once = |drive: &Drive, password: &str| {
        let password = Secret::new(password).unwrap();
        let login = Some((drive.user.as_ref().unwrap(), &password));
        connect_once(None, &share(drive), login, CONNECT_TEMPORARY)
    };
    let clean = || {
        for drive in [&typed, &other, &same] {
            while cancel(&share(drive), 0).is_ok() {}
        }
    };
    let mut told = Vec::new();
    let mut fooled = false;
    for (name, drive) in [
        ("zadané heslo, ten istý adresár", &typed),
        ("zadané heslo, iný adresár", &other),
        ("prihlásené konto", &same),
    ] {
        // Otvorený priečinok drží spojenie, ktoré Windows vytvoril sám.
        let mut folder = None;
        if drive.path.server() == typed.path.server() {
            once(&typed, &bench.0).unwrap();
        } else {
            folder = fs::read_dir(drive.path.to_string()).ok();
            told.push(format!("{name}: spojenie je {}", folder.is_some()));
        }
        let windows = once(drive, WRONG).map_err(|error| error.to_string());
        let zora = connect(drive, WRONG);
        fooled |= zora.is_ok();
        told.push(format!("{name}: Windows {windows:?}, ZORA {zora:?}"));
        drop(folder);
        clean();
    }
    message("notice", "Zlé heslo pri živom spojení k serveru", &told);
    assert!(!fooled, "{told:?}");

    once(&typed, &bench.0).unwrap();
    connect(&typed, &bench.0).unwrap();
    disconnect(&typed).unwrap();
    clean();
    [typed, other, same].iter().for_each(nothing_left);
}

#[test]
#[ignore = "mení sieťové disky, kontá a zdieľanie"]
fn network_drive_is_connected_remembered_and_removed() {
    let _guard = permitted();
    let bench = Bench::new();
    let letter = free_letters(&ThisComputer)[0];
    let (server, other) = ("127.0.0.1", "localhost");
    let mut told = Vec::new();

    for (server, share, user, password, expected) in [
        (
            server,
            SHARE,
            USER,
            "zle-heslo",
            "neprijal meno alebo heslo",
        ),
        (
            server,
            SHARE,
            "zora-nikto",
            "x",
            "neprijal meno alebo heslo",
        ),
        (server, SHARE, BARE, "", "nemá heslo"),
        (server, "zora-nie-je", USER, &bench.0, "taký adresár nie je"),
        (
            server,
            r"zora-adresar\nie je",
            USER,
            &bench.0,
            "taký adresár nie je",
        ),
        (
            server,
            "zora-zakaz",
            USER,
            &bench.0,
            "nemá k adresáru prístup",
        ),
        ("zora-taky-nie-je", SHARE, USER, &bench.0, "sa nenašiel"),
    ] {
        let drive = target(letter, server, share, user);
        let error = connect(&drive, password).unwrap_err();
        told.push(format!("{expected}: {error}"));
        assert!(error.contains(expected), "čakám „{expected}“: {error}");
        nothing_left(&drive);
    }

    password_beside_a_connection(&bench, letter);

    let drive = target(letter, server, SHARE, USER);
    connect(&drive, &bench.0).unwrap();
    let list = powershell(&["-Command", "cmdkey /list; net use"]);
    for part in ["target=127.0.0.1", USER, &letter.to_string()] {
        assert!(list.contains(part), "chýba {part}: {list}");
    }
    assert!(!list.contains(&bench.0));
    let file = format!(r"{letter}\skúška.txt");
    fs::write(&file, "text").unwrap();

    // iné konto k tomu istému serveru
    let foreign = target(free_letters(&ThisComputer)[0], server, SHARE, BARE);
    let error = connect(&foreign, "").unwrap_err();
    assert!(error.contains("pod iným menom"), "{error}");

    // Otvorený súbor: disk ostane aj po ďalšom prihlásení a neskôr sa dá odpojiť.
    let open = fs::File::open(&file).unwrap();
    let [_, disk] = places(&drive);
    let before = found(&disk);
    let error = disconnect(&drive).unwrap_err();
    assert!(error.contains("otvorené"), "{error}");
    assert_eq!(found(&disk), before);
    drop(open);
    disconnect(&drive).unwrap();
    nothing_left(&drive);
    let key = format!(r"Network\{}", char::from(letter));
    assert_eq!(
        registry::read(Hive::CurrentUser, &key, "RemotePath"),
        Ok(None)
    );

    // Údaje od iného programu: nedajú sa prepísať ani zmazať.
    let add = "cmdkey /add:localhost /user:zora-konto /pass:$env:ZORA_SKUSKA_HESLO";
    powershell(&["-Command", add]);
    let drive = target(letter, other, SHARE, USER);
    let [login, _] = places(&drive);
    let foreign = found(&login);
    let State::NetworkLogin(Some(now)) = &foreign else {
        panic!("{foreign:?}");
    };
    assert!(!now.by_zora);
    assert!(connect(&drive, &bench.0).unwrap_err().contains("medzitým"));
    let refused = ThisComputer.write(&login, &State::NetworkLogin(None));
    assert!(refused.is_err());
    assert_eq!(found(&login), foreign);
    powershell(&["-Command", "cmdkey /delete:localhost"]);

    // Údaje, ktoré uložila ZORA a potom ich niekto prepísal, už jej nie sú.
    connect(&drive, &bench.0).unwrap();
    powershell(&["-Command", add]);
    assert_eq!(found(&login), foreign);
    assert!(disconnect(&drive).unwrap_err().contains("neuložila"));
    powershell(&["-Command", "cmdkey /delete:localhost"]);
    nothing_left(&drive);

    // Konto bez hesla, keď ho server pustí. Vlastný názov servera, aby neprekážalo staré spojenie.
    let allow = r"Set-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Control\Lsa LimitBlankPasswordUse 0; hostname";
    let name = powershell(&["-Command", allow]);
    let drive = target(letter, name.trim(), SHARE, BARE);
    connect(&drive, "").unwrap();
    fs::write(&file, "bez hesla").unwrap();
    disconnect(&drive).unwrap();
    nothing_left(&drive);
    assert!(Server::try_from(name.trim().to_owned()).is_ok());
    message("notice", "Sieťový disk", &told);
}
