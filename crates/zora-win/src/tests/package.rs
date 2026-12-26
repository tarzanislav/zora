//! Podpísaný balík MSI na skutočnom Windows. Súbory s pravým podpisom Google aj podvrhy skúša
//! `crates/zora-cli/tests/zoznam.ps1` a `programy.ps1`; tu sú tie, ktoré má každý počítač.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use zora_core::programs::{Evidence, Identity};

use crate::files::lock_file;
use crate::installed::is_in_account;
use crate::package::SignedPackage;
use crate::process::system_folder;
use crate::version::processor;

fn signature(path: &Path) -> String {
    let file = lock_file(path).unwrap();
    let package = SignedPackage::new(&file, path);
    // Bez podpisu niet čo odvolať, aj keby Windows na internet nemohol.
    assert!(!package.is_revoked(), "{}", path.display());
    let reason = package.signature().unwrap_err();
    assert!(reason.starts_with("súbor"), "{reason}");
    reason
}

#[test]
fn only_a_package_can_have_the_signature_of_a_package() {
    let folder = std::env::temp_dir().join(format!("zora-balik-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let put = |name: &str, content: &[u8]| -> PathBuf {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        path
    };
    // Prázdny súbor, text a pravý program Windows premenovaný na balík. Ten posledný by ako program
    // podpis mať mohol, ako balík ho nemá nikdy.
    let program = fs::read(system_folder().unwrap().join("msiexec.exe")).unwrap();
    for (name, content) in [
        ("prazdny.msi", &b""[..]),
        ("text.msi", b"toto nie je balik"),
        ("program.msi", &program),
    ] {
        let path = put(name, content);
        signature(&path);
        let file = File::open(&path).unwrap();
        let package = SignedPackage::new(&file, &path);
        assert_eq!(package.size(), Ok(content.len() as u64));
        assert!(package.package().unwrap_err().contains("ako balík MSI"));
        let mut again = Vec::new();
        for _ in 0..2 {
            again.clear();
            package.content().unwrap().read_to_end(&mut again).unwrap();
            assert_eq!(again, content);
        }
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn processor_and_account_records_can_be_read() {
    // Skúška beží ako program pre procesor počítača, takže sa musia zhodnúť.
    let arm = cfg!(target_arch = "aarch64");
    let found = format!("{:?}", processor().unwrap());
    assert_eq!(found == "Arm64", arm, "{found}");
    let nobody = Identity {
        key: Some("{0A1B2C3D-0000-1111-2222-333344445555}".to_owned()),
        upgrade_code: Some("{0A1B2C3D-0000-1111-2222-333344446666}".to_owned()),
        name: "ZORA, ktorá neexistuje".to_owned(),
    };
    assert_eq!(is_in_account(&nobody), Ok(false));
}
