//! Upratovanie Windows na konte v pamäti: zoznam, čo v ňom nesmie byť, záznam, odobratie a vrátenie.

use std::fs;
use std::path::PathBuf;

use zora_core::apps::{
    App, EMBEDDED, Item, Removal, Removed, Return, embedded, load, outlook, remove, restore,
    separate,
};
use zora_core::choice::Choice;

#[path = "parts/account.rs"]
mod account;

use account::{Account, GAME, WEATHER};

/// Rodinné mená balíkov, ktoré Windows 11 označuje ako neodoberateľné, a tých, ktoré sa odobrať dajú,
/// ale nemajú: obchod, zabezpečenie, prehliadač, kodeky, rámce a nástroje na bežnú prácu.
const NEVER: &[&str] = &[
    "MicrosoftWindows.Client.CBS_cw5n1h2txyewy",
    "MicrosoftWindows.Client.Core_cw5n1h2txyewy",
    "MicrosoftWindows.Client.FileExp_cw5n1h2txyewy",
    "MicrosoftWindows.Client.OOBE_cw5n1h2txyewy",
    "MicrosoftWindows.Client.Photon_cw5n1h2txyewy",
    "MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy",
    "MicrosoftWindows.Client.WebExperience_cw5n1h2txyewy",
    "MicrosoftWindows.CrossDevice_cw5n1h2txyewy",
    "MicrosoftWindows.UndockedDevKit_cw5n1h2txyewy",
    "Microsoft.Windows.ShellExperienceHost_cw5n1h2txyewy",
    "Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy",
    "windows.immersivecontrolpanel_cw5n1h2txyewy",
    "Microsoft.LockApp_cw5n1h2txyewy",
    "Microsoft.AAD.BrokerPlugin_cw5n1h2txyewy",
    "Microsoft.Windows.CloudExperienceHost_cw5n1h2txyewy",
    "Microsoft.BioEnrollment_cw5n1h2txyewy",
    "Microsoft.Windows.ContentDeliveryManager_cw5n1h2txyewy",
    "Windows.PrintDialog_cw5n1h2txyewy",
    "Microsoft.AccountsControl_cw5n1h2txyewy",
    "c5e2524a-ea46-4f67-841f-6a9465d9d515_cw5n1h2txyewy",
    "1527c705-839a-4832-9118-54d4Bd6a0c89_cw5n1h2txyewy",
    "Microsoft.Windows.SecureAssessmentBrowser_cw5n1h2txyewy",
    "Microsoft.Windows.OOBENetworkCaptivePortal_cw5n1h2txyewy",
    "Microsoft.Windows.OOBENetworkConnectionFlow_cw5n1h2txyewy",
    "Microsoft.XboxGameCallableUI_cw5n1h2txyewy",
    "Microsoft.Windows.PrintQueueActionCenter_cw5n1h2txyewy",
    "Microsoft.Windows.ParentalControls_cw5n1h2txyewy",
    "Microsoft.Windows.AssignedAccessLockApp_cw5n1h2txyewy",
    "Microsoft.Windows.CapturePicker_cw5n1h2txyewy",
    "Microsoft.Windows.PeopleExperienceHost_cw5n1h2txyewy",
    "Microsoft.CredDialogHost_cw5n1h2txyewy",
    "Microsoft.Windows.Apprep.ChxApp_cw5n1h2txyewy",
    "Microsoft.Win32WebViewHost_cw5n1h2txyewy",
    "Microsoft.SecHealthUI_8wekyb3d8bbwe",
    "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe",
    "Microsoft.ECApp_8wekyb3d8bbwe",
    "Microsoft.Windows.NarratorQuickStart_8wekyb3d8bbwe",
    "Microsoft.AsyncTextService_8wekyb3d8bbwe",
    "Microsoft.WindowsStore_8wekyb3d8bbwe",
    "Microsoft.StorePurchaseApp_8wekyb3d8bbwe",
    "Microsoft.Services.Store.Engagement_8wekyb3d8bbwe",
    "Microsoft.MicrosoftEdge.Stable_8wekyb3d8bbwe",
    "Microsoft.HEIFImageExtension_8wekyb3d8bbwe",
    "Microsoft.HEVCVideoExtension_8wekyb3d8bbwe",
    "Microsoft.VP9VideoExtensions_8wekyb3d8bbwe",
    "Microsoft.AV1VideoExtension_8wekyb3d8bbwe",
    "Microsoft.AVCEncoderVideoExtension_8wekyb3d8bbwe",
    "Microsoft.MPEG2VideoExtension_8wekyb3d8bbwe",
    "Microsoft.WebMediaExtensions_8wekyb3d8bbwe",
    "Microsoft.WebpImageExtension_8wekyb3d8bbwe",
    "Microsoft.RawImageExtension_8wekyb3d8bbwe",
    "Microsoft.ApplicationCompatibilityEnhancements_8wekyb3d8bbwe",
    "Microsoft.XboxIdentityProvider_8wekyb3d8bbwe",
    "Microsoft.VCLibs.140.00_8wekyb3d8bbwe",
    "Microsoft.UI.Xaml.2.8_8wekyb3d8bbwe",
    "Microsoft.NET.Native.Runtime.2.2_8wekyb3d8bbwe",
    "Microsoft.WindowsAppRuntime.1.8_8wekyb3d8bbwe",
    "Microsoft.Windows.Photos_8wekyb3d8bbwe",
    "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
    "Microsoft.WindowsNotepad_8wekyb3d8bbwe",
    "Microsoft.Paint_8wekyb3d8bbwe",
    "Microsoft.ScreenSketch_8wekyb3d8bbwe",
    "Microsoft.WindowsCamera_8wekyb3d8bbwe",
    "Microsoft.WindowsTerminal_8wekyb3d8bbwe",
    "Microsoft.GetHelp_8wekyb3d8bbwe",
    "MicrosoftCorporationII.QuickAssist_8wekyb3d8bbwe",
];

fn with_family(family: &str) -> String {
    EMBEDDED.1.replacen(GAME, family, 1)
}

fn problem(text: &str) -> String {
    let problems = load("vzor.json", text).unwrap_err().into_iter();
    let texts: Vec<String> = problems.map(|problem| problem.message).collect();
    texts.join("; ")
}

#[test]
fn embedded_list_is_exactly_the_agreed_one() {
    let names: Vec<String> = embedded()
        .unwrap()
        .into_iter()
        .map(|app| app.name)
        .collect();
    assert_eq!(
        names,
        [
            "Solitaire",
            "Počasie",
            "Správy",
            "Clipchamp",
            "Centrum pripomienok"
        ]
    );
}

#[test]
fn what_windows_or_people_need_is_refused() {
    for family in NEVER {
        for family in [(*family).to_owned(), family.to_uppercase()] {
            let problem = problem(&with_family(&family));
            assert!(problem.contains("nesmie"), "{family}: {problem}");
        }
    }
}

#[test]
fn list_is_read_strictly() {
    for (from, to, expected) in [
        ("\"format\": 1", "\"format\": 2", "verzia"),
        ("\"format\": 1", "\"format\": 1, \"navyse\": 1", "navyse"),
        ("\"level\": \"lite\",\n", "", "level"),
        ("\"lite\"", "\"tiny\"", "tiny"),
        (GAME, "Microsoft.Hra", "rodinné meno"),
        (GAME, "Microsoft.Hra_8wekyb3d8bbw!", "rodinné meno"),
        (GAME, "..\\\\Hra_8wekyb3d8bbwe", "rodinné meno"),
        (GAME, WEATHER, "už má iná"),
        ("aplikacia.solitaire", "program.solitaire", "označenie"),
        ("aplikacia.solitaire", "aplikacia.pocasie", "už má iná"),
        ("\"Solitaire\"", "\"\"", "prázdny"),
        ("\"Solitaire\"", "\"Počasie\"", "už má iná"),
    ] {
        let text = EMBEDDED.1.replacen(from, to, 1);
        assert_ne!(text, EMBEDDED.1, "{from}");
        let problem = problem(&text);
        assert!(problem.contains(expected), "{from} → {to}: {problem}");
    }
}

#[test]
fn choice_is_split_and_strangers_are_refused() {
    let apps = embedded().unwrap();
    let choice = |id: &str, text: Option<&str>| Choice {
        id: id.to_owned(),
        text: text.map(ToOwned::to_owned),
    };
    let mixed = vec![
        choice("konto.pripony-suborov", None),
        choice("aplikacia.pocasie", None),
    ];
    let (chosen, others) = separate(&apps, mixed).unwrap();
    assert_eq!((chosen[0].family.as_str(), others.len()), (WEATHER, 1));
    for wrong in [
        vec![choice("aplikacia.obchod", None)],
        vec![choice("aplikacia.pocasie", Some("x"))],
        vec![choice("aplikacia.pocasie", None); 2],
    ] {
        assert!(separate(&apps, wrong).is_err());
    }
}

/// Priečinok konta, ktorý po skúške zmizne.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("zora-apps-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn removed(&self) -> Removed {
        Removed::new(&self.0)
    }

    fn file(&self) -> PathBuf {
        self.0.join("aplikacie.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn app(family: &str) -> App {
    let mut apps = embedded().unwrap().into_iter();
    apps.find(|app| app.family == family).unwrap()
}

fn item(family: &str) -> Item {
    Item {
        family: family.to_owned(),
        package: format!("{family}!1.0"),
    }
}

fn families(removed: &Removed) -> Vec<String> {
    let items = removed.items().unwrap().into_iter();
    items.map(|item| item.family).collect()
}

#[test]
fn removed_app_is_recorded_and_returned() {
    let (account, folder) = (Account::new(), Folder::new("cely"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    let gone = Removal::Removed { stays: Some(true) };
    for family in [GAME, WEATHER] {
        assert_eq!(remove(&app(family), &account, &removed), gone);
    }
    assert_eq!(families(&removed), [GAME, WEATHER]);
    assert!(account.own.borrow().is_empty());
    // Druhý raz niet čo a Windows sa už nežiada o nič.
    assert_eq!(remove(&app(GAME), &account, &removed), Removal::Missing);
    assert_eq!(account.calls.borrow().len(), 2);

    assert_eq!(outlook(&item(GAME), &list, &account), Return::Returned);
    assert_eq!(account.calls.borrow().len(), 2);
    for family in [GAME, WEATHER] {
        let returned = restore(&item(family), &list, &account, &removed);
        assert_eq!(returned, Return::Returned);
    }
    assert_eq!(*account.own.borrow(), [GAME, WEATHER]);
    assert!(families(&removed).is_empty() && !folder.file().exists());
}

#[test]
fn nothing_is_removed_without_a_record() {
    let (account, folder) = (Account::new(), Folder::new("bez-zaznamu"));
    fs::create_dir(folder.file()).unwrap();
    let failed = remove(&app(GAME), &account, &folder.removed());
    assert!(matches!(failed, Removal::Failed(_)), "{failed:?}");
    assert!(account.calls.borrow().is_empty() && account.own.borrow().len() == 2);
}

#[test]
fn running_app_is_left_alone() {
    let (mut account, folder) = (Account::new(), Folder::new("bezi"));
    account.running = true;
    let removed = folder.removed();
    assert_eq!(remove(&app(GAME), &account, &removed), Removal::Running);
    assert!(account.calls.borrow().is_empty() && families(&removed).is_empty());
}

/// O výsledku rozhoduje zoznam konta, nie odpoveď Windows.
#[test]
fn list_of_the_account_decides_not_the_answer() {
    let (mut account, folder) = (Account::new(), Folder::new("odpoved"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    account.works = false;
    for (error, expected) in [(Some("chyba 5"), "chyba 5"), (None, "ostala")] {
        account.error = error;
        let failed = remove(&app(GAME), &account, &removed);
        assert!(matches!(&failed, Removal::Failed(why) if why.contains(expected)));
        assert!(families(&removed).is_empty());
    }
    account.works = true;
    account.error = Some("chyba 5");
    let done = remove(&app(GAME), &account, &removed);
    assert_eq!(done, Removal::Removed { stays: Some(true) });

    account.works = false;
    for (error, expected) in [(Some("chyba 6"), "chyba 6"), (None, "neukázala")] {
        account.error = error;
        let failed = restore(&item(GAME), &list, &account, &removed);
        assert!(matches!(&failed, Return::Failed(why) if why.contains(expected)));
        assert_eq!(families(&removed), [GAME]);
    }
}

/// Keď balík nečaká na nové kontá, z konta sa nedá zistiť, či ho má iné. Vráti sa aj tak.
#[test]
fn package_of_another_account_returns_too() {
    let (mut account, folder) = (Account::new(), Folder::new("ine-konto"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    account.others_only = true;
    let done = remove(&app(GAME), &account, &removed);
    assert_eq!(done, Removal::Removed { stays: None });
    assert_eq!(removed.items().unwrap(), [item(GAME)]);
    assert_eq!(outlook(&item(GAME), &list, &account), Return::Returned);
    let returned = restore(&item(GAME), &list, &account, &removed);
    assert_eq!(returned, Return::Returned);
    // Nemal ho nikto iný, preto po odobratí zmizol.
    account.computer.borrow_mut().clear();
    let done = remove(&app(GAME), &account, &removed);
    assert_eq!(done, Removal::Removed { stays: Some(false) });
}

/// Balík medzitým odobral všetkým niekto iný. Ostatné sa vrátia a záznam sa o ňom už nezmieňuje.
#[test]
fn vanished_package_does_not_block_the_others() {
    let (mut account, folder) = (Account::new(), Folder::new("zanikol"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    for family in [GAME, WEATHER] {
        remove(&app(family), &account, &removed);
    }
    account.computer.borrow_mut().retain(|own| own != GAME);
    account.error = Some("0x80073CF9");
    assert_eq!(outlook(&item(GAME), &list, &account), Return::Gone);
    assert_eq!(
        restore(&item(GAME), &list, &account, &removed),
        Return::Gone
    );
    let other = restore(&item(WEATHER), &list, &account, &removed);
    assert_eq!(other, Return::Returned);
    assert!(families(&removed).is_empty());

    // Keď sa nedá zistiť, či balík v počítači je, záznam ostane a dá sa to skúsiť znova.
    remove(&app(WEATHER), &account, &removed);
    account.computer.borrow_mut().clear();
    account.blind = true;
    assert_eq!(outlook(&item(WEATHER), &list, &account), Return::Returned);
    let failed = Return::Failed("0x80073CF9".to_owned());
    assert_eq!(restore(&item(WEATHER), &list, &account, &removed), failed);
    assert_eq!(families(&removed), [WEATHER]);
}

#[test]
fn app_returned_by_someone_else_only_leaves_the_record() {
    let (account, folder) = (Account::new(), Folder::new("iny"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    remove(&app(GAME), &account, &removed);
    account.own.borrow_mut().push(GAME.to_owned());
    assert_eq!(outlook(&item(GAME), &list, &account), Return::Present);
    let present = restore(&item(GAME), &list, &account, &removed);
    assert_eq!(present, Return::Present);
    assert_eq!(account.calls.borrow().len(), 1);
    assert!(families(&removed).is_empty());
}

/// Do priečinka konta vie zapísať hocikto pod tým istým kontom.
#[test]
fn record_is_not_trusted() {
    let (account, folder) = (Account::new(), Folder::new("podvrh"));
    let (list, removed) = (embedded().unwrap(), folder.removed());
    let stranger = "Cudzia.Aplikacia_8wekyb3d8bbwe";
    let text =
        format!(r#"{{ "format": 1, "removed": [{{ "family": "{stranger}", "package": "x" }}] }}"#);
    fs::write(folder.file(), text).unwrap();
    assert_eq!(families(&removed), [stranger]);
    let unknown = restore(&item(stranger), &list, &account, &removed);
    assert_eq!(unknown, Return::Unknown);
    assert!(account.calls.borrow().is_empty());
    assert_eq!(families(&removed), [stranger]);

    for wrong in [
        "",
        "{}",
        r#"{ "format": 2, "removed": [] }"#,
        r#"{ "format": 1, "removed": [], "x": 1 }"#,
        &format!(
            r#"{{ "format": 1, "removed": ["{}"] }}"#,
            "a".repeat(70_000)
        ),
    ] {
        fs::write(folder.file(), wrong).unwrap();
        assert!(removed.items().is_err());
        let failed = remove(&app(GAME), &account, &removed);
        assert!(matches!(failed, Removal::Failed(_)));
        assert!(account.calls.borrow().is_empty());
        assert_eq!(fs::read_to_string(folder.file()).unwrap(), wrong);
    }
}
