//! Súčasť SMB 1 na skutočnom Windows: zapnutie, odobratie a vrátenie. Čo sa ukáže až po reštarte, sa tu
//! overiť nedá, stroj by sa do skúšky už nevrátil.

use std::time::Instant;

use zora_core::smb1::{Part, Smb1};
use zora_core::state::{Place, State};
use zora_core::system::System;

use super::{found, message, permitted, powershell};
use crate::ThisComputer;
use crate::smb1::{Session, listed, remark, traces, write};

/// Stav podľa dism.exe a WMI, a čo pribudlo medzi službami.
fn independent() -> String {
    let command = r#"
$wmi = (Get-CimInstance Win32_OptionalFeature -Filter "Name LIKE 'SMB1Protocol%'" | Sort-Object Name | ForEach-Object { "$($_.Name.Substring(12))=$($_.InstallState)" }) -join ' '
$dism = foreach ($n in 'SMB1Protocol', 'SMB1Protocol-Client', 'SMB1Protocol-Server', 'SMB1Protocol-Deprecation') { "$($n.Substring(12))=$((dism.exe /English /Online /Get-FeatureInfo /FeatureName:$n | Select-String '^State : (.*)$').Matches.Groups[1].Value)" }
$sluzby = foreach ($s in 'mrxsmb10', 'srv', 'bowser', 'Browser') { "$s=$(Test-Path HKLM:\SYSTEM\CurrentControlSet\Services\$s)" }
"WMI [$wmi] dism [$($dism -join ' ')] sluzby [$($sluzby -join ' ')] ovladac $(Test-Path $env:windir\System32\drivers\mrxsmb10.sys)"
"#;
    powershell(&["-Command", command]).trim().to_owned()
}

fn parts(parts: &[Part]) -> Smb1 {
    Smb1(parts.iter().copied().collect())
}

/// Program, ktorý si DISM pri práci spustí s právami správcu, nesmie bežať odtiaľ, kam zapíše konto.
#[test]
#[ignore = "spúšťa DISM"]
fn dism_works_only_in_a_folder_of_administrators() {
    let _one = permitted();
    let _session = Session::open().unwrap();
    let command = "(Get-CimInstance Win32_Process -Filter \"Name='DismHost.exe'\").ExecutablePath; \"docasny $env:TEMP\"";
    let text = powershell(&["-Command", command]);
    message("notice", "DismHost", std::slice::from_ref(&text));
    let host = text.lines().next().unwrap().to_lowercase();
    assert!(host.starts_with(r"c:\windows\system32\"), "{text}");
}

/// DISM má vlastný chránený dočasný priečinok: po sebe ho uprace a zvyšok presného tvaru po páde zmaže
/// ďalší beh, iných priečinkov sa nedotkne.
#[test]
#[ignore = "spúšťa DISM a zapisuje do System32"]
fn dism_scratch_folder_is_cleaned_up() {
    let _one = permitted();
    let system = crate::process::system_folder().unwrap();
    let ours = |n: &str| n.starts_with("Zora-dism-") && n != "Zora-dism-nie-nas";
    let count = || {
        std::fs::read_dir(&system)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| ours(n))
            .count()
    };
    // Zvyšok po páde: priečinok presného tvaru so súborom; a cudzí priečinok, ktorého sa ZORA nesmie dotknúť.
    let leftover = system.join("Zora-dism-00000000000000000000000000000000");
    let keep = system.join("Zora-dism-nie-nas");
    let _ = std::fs::remove_dir_all(&leftover);
    let _ = std::fs::remove_dir_all(&keep);
    std::fs::create_dir(&leftover).unwrap();
    std::fs::write(leftover.join("podvrh.dll"), b"x").unwrap();
    std::fs::create_dir(&keep).unwrap();

    let session = Session::open().unwrap();
    // Zvyšok presného tvaru zmizol, cudzí ostal a vznikol práve jeden nový priečinok ZORY.
    let after_open = (leftover.exists(), keep.exists(), count());
    drop(session);
    // Po zatvorení spojenia (alebo najneskôr pri ďalšom behu) po sebe ZORA uprace.
    let next = Session::open().unwrap();
    let after_next = count();
    drop(next);
    message(
        "notice",
        "Dočasný priečinok DISM",
        &[format!(
            "po otvorení {after_open:?}, po ďalšom behu {after_next}"
        )],
    );
    for name in [leftover, keep] {
        let _ = std::fs::remove_dir_all(name);
    }
    assert_eq!(
        after_open,
        (false, true, 1),
        "otvorenie neupratalo zvyšok alebo vzal cudzí priečinok"
    );
    assert_eq!(after_next, 1, "ďalší beh nenechal práve jeden priečinok");
}

#[test]
#[ignore = "zapína a odoberá SMB 1"]
fn protocol_is_removed_and_exactly_the_same_parts_return() {
    let _one = permitted();
    let mut lines = Vec::new();
    let mut step = |what: &str, wanted: Option<&Smb1>| {
        let start = Instant::now();
        let done = wanted.map(write);
        let time = start.elapsed().as_millis();
        let (now, listed) = (found(&Place::Smb1), listed());
        lines.push(format!(
            "{what}: {done:?} za {time} ms; ZORA {now:?}, bez práv {listed:?}; {}",
            independent()
        ));
        (done, now)
    };
    let (_, original) = step("na začiatku", None);
    let client = parts(&[Part::Protocol, Part::Client]);
    // Windows Server ani súbory protokolu nemá a sám ich nestiahne.
    if ThisComputer.windows().unwrap().edition.is_none() {
        let (refused, now) = step("bez súborov", Some(&client));
        message("notice", "SMB 1 na serveri", &lines);
        assert!(
            format!("{refused:?}").contains("súbory SMB 1"),
            "{refused:?}"
        );
        assert_eq!(now, original);
        return;
    }
    let results = [
        step("zapnutý iba prístup k iným", Some(&client)),
        step("odobratý", Some(&Smb1::default())),
        step("vrátený", Some(&client)),
        step("zapnuté všetko", Some(&parts(&Part::ALL))),
        step("znova odobratý", Some(&Smb1::default())),
    ];
    let start = Instant::now();
    let found_traces = traces();
    lines.push(format!(
        "stopy: {found_traces:?} za {} ms, {:?}",
        start.elapsed().as_millis(),
        remark()
    ));
    let start = Instant::now();
    let _ = listed();
    lines.push(format!("WMI za {} ms", start.elapsed().as_millis()));
    message("notice", "SMB 1", &lines);
    let wanted = [
        client.clone(),
        Smb1::default(),
        client,
        parts(&Part::ALL),
        Smb1::default(),
    ];
    for ((done, now), wanted) in results.into_iter().zip(wanted) {
        assert_eq!((done, now), (Some(Ok(())), State::Smb1(wanted)));
    }
    assert_eq!(found(&Place::Smb1), original);
}
