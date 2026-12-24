//! Balíky aplikácií konta na skutočnom Windows. Celú cestu v okne pod obyčajným kontom skúša
//! `app/tests/aplikacie.ps1`.

use std::time::Instant;

use zora_core::apps::{Packages, embedded};

use crate::packages::AccountPackages;
use crate::tests::{message, permitted, powershell};

const STORE: &str = "Microsoft.WindowsStore_8wekyb3d8bbwe";

/// Čo o balíkoch tohto konta hovorí Windows: rodinné meno a celé meno.
fn list() -> Vec<(String, String)> {
    // Balíky ukáže iba starší PowerShell. Jednoduché úvodzovky: $_ nemá nahradiť ten novší.
    let script = "powershell.exe -NoProfile -Command 'Get-AppxPackage | ForEach-Object { \
                  $_.PackageFamilyName, $_.PackageFullName -join [char] 124 }'";
    let text = powershell(&["-Command", script]);
    let pair = |line: &str| {
        let (family, full) = line.trim().split_once('|')?;
        Some((family.to_owned(), full.to_owned()))
    };
    text.lines().filter_map(pair).collect()
}

#[test]
fn packages_agree_with_windows() {
    let all = list();
    assert!(!all.is_empty());
    let apps = embedded().unwrap();
    let families = apps.iter().map(|app| app.family.as_str());
    for family in families.chain([STORE, "Taka.Aplikacia_8wekyb3d8bbwe"]) {
        let expected = all.iter().find(|(own, _)| own == family);
        let expected = expected.map(|(_, full)| full.clone());
        let found = AccountPackages.find(family).unwrap();
        assert!(
            found == expected,
            "{family}: {found:?}, Windows {expected:?}"
        );
        AccountPackages.is_running(family).unwrap();
    }
    assert!(
        !AccountPackages
            .is_prepared("Taka.Aplikacia_8wekyb3d8bbwe")
            .unwrap()
    );
    let store = AccountPackages.find(STORE).unwrap();
    assert!(store.is_none_or(|store| AccountPackages.is_staged(&store) == Ok(true)));
    assert!(AccountPackages.find("bez\0konca").is_err());
}

/// Skúšobný program balík nemá, Prieskumník tiež nie; Štart áno a beží stále.
#[test]
fn running_app_is_recognized() {
    let start = "Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy";
    let running = powershell(&[
        "-Command",
        "@(Get-Process StartMenuExperienceHost -ErrorAction SilentlyContinue).Count",
    ]);
    assert_eq!(
        AccountPackages.is_running(start).unwrap(),
        running.trim() != "0"
    );
}

/// Odoberie sa prvá aplikácia, ktorú konto má, a tá istá sa vráti. Windows Server žiadnu nemá.
#[test]
#[ignore = "mení aplikácie konta"]
fn app_is_removed_and_returned() {
    let _guard = permitted();
    let packages = AccountPackages;
    let apps = embedded().unwrap();
    let here = |family: &str| packages.find(family).unwrap();
    let Some(app) = apps.iter().find(|app| here(&app.family).is_some()) else {
        message("notice", "Balíky", &["zo zoznamu tu nie je nič".to_owned()]);
        return;
    };
    let family = app.family.as_str();
    let full = here(family).unwrap();
    let there = || (packages.is_prepared(family), packages.is_staged(&full));
    let before = there();
    let clock = Instant::now();
    packages.remove(&full).unwrap();
    let removed = clock.elapsed();
    assert_eq!(here(family), None);
    assert!(list().iter().all(|(own, _)| own != family), "{family}");
    // Druhý raz niet čo odobrať. Niektorý Windows to hlási ako chybu, iný nie; ZORA sa preto riadi
    // zoznamom, nie odpoveďou.
    let again = packages.remove(&full);
    let after = there();
    let clock = Instant::now();
    packages.register(family).unwrap();
    let returned = clock.elapsed();
    assert_eq!(here(family), Some(full.clone()));
    assert!(list().contains(&(family.to_owned(), full.clone())));
    let nothing = packages
        .register("Taka.Aplikacia_8wekyb3d8bbwe")
        .unwrap_err();
    assert!(nothing.contains("0x"), "{nothing}");
    message(
        "notice",
        "Balíky",
        &[
            format!("{full}: odobratie {removed:.1?}, vrátenie {returned:.1?}"),
            format!("čaká na nové kontá, súbory v počítači: pred {before:?}, po {after:?}"),
            format!(
                "balík, ktorý nie je: {:?}",
                packages.is_staged(&format!("Taka{full}"))
            ),
            format!("druhé odobratie: {again:?}"),
            format!("vrátenie neznámej: {nothing}"),
        ],
    );
}
