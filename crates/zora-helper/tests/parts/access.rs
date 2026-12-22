//! Posúdenie zabezpečenia priečinkov.

use zora_helper::access::{FolderAccess, is_protected, of_folder};

const ME: &str = "S-1-5-21-1-2-3-1001";

#[test]
fn only_administrators_may_own_and_change_records() {
    for good in [
        "O:BAD:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;BU)",
        "O:SYD:AI(A;ID;FA;;;BA)(A;ID;FA;;;SY)(A;ID;0x1200a9;;;BU)",
        "O:BAD:P(D;;FA;;;WD)(A;;FA;;;BA)(A;;FRFX;;;AU)(A;;GXGR;;;WD)",
    ] {
        assert_eq!(is_protected(good), Ok(()), "{good}");
    }
    for bad in [
        // cudzí vlastník, aj keď sú práva v poriadku
        "O:S-1-5-21-1-2-3-1001D:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)",
        "O:BUD:P(A;;FA;;;BA)",
        // bežné kontá smú pridávať, meniť, mazať alebo meniť práva
        "O:BAD:P(A;;FA;;;BA)(A;;0x1301bf;;;BU)",
        "O:BAD:P(A;;FA;;;BA)(A;CI;DCLCRPCR;;;BU)",
        "O:BAD:P(A;;FA;;;BA)(A;;0x100002;;;BU)",
        "O:BAD:P(A;;FA;;;BA)(A;;SD;;;AU)",
        "O:BAD:P(A;;FA;;;BA)(A;;WD;;;IU)",
        "O:BAD:P(A;;FA;;;BA)(A;;GW;;;WD)",
        // práva iba pre nový obsah
        "O:BAD:P(A;;FA;;;BA)(A;OICIIO;FA;;;CO)",
        // bez zoznamu prístupov smie všetko každý
        "O:BAD:NO_ACCESS_CONTROL",
        "O:BAD:P",
        // čomu ZORA nerozumie
        "O:BAD:P(XA;;FA;;;BU;(WIN://x))",
        "O:BAD:P(OA;;FA;;;BA)",
        "O:BAD:P(A;;QQ;;;BA)",
        "O:BAD:P(A;;0xZZ;;;BA)",
        "O:BAD:P(A;;FA;;;BA",
        "O:BAD:P(A;;FA;;;BA)x",
        "O:BAD:P(A;;FA;x;;BA)",
        "O:BA",
        "D:P(A;;FA;;;BA)",
        "",
        "O:BAD:P(A;ž;FA;;;BA)",
    ] {
        assert!(is_protected(bad).is_err(), "{bad}");
    }
}

#[test]
fn program_folder_is_judged_without_false_certainty() {
    let windows = "O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;FA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;OICIIO;GA;;;CO)(A;;0x1301bf;;;SY)(A;;0x1200a9;;;BU)";
    let downloads = format!("O:{ME}D:AI(A;OICIID;FA;;;SY)(A;OICIID;FA;;;BA)(A;OICIID;FA;;;{ME})");
    let root = "O:BAD:PAI(A;OICI;FA;;;BA)(A;OICIIO;SDGXGWGR;;;AU)(A;;LC;;;AU)(A;OICI;FA;;;SY)";
    let shared = format!("O:{ME}D:AI(A;;FA;;;BA)(A;;0x1301bf;;;AU)");
    for (sddl, expected) in [
        (windows, FolderAccess::OnlyAdministrators),
        (&downloads, FolderAccess::ThisAccount),
        (root, FolderAccess::Others),
        (&shared, FolderAccess::Others),
        ("O:WDD:NO_ACCESS_CONTROL", FolderAccess::Others),
        ("O:S-1-5-21-9-9-9-1002D:P(A;;FA;;;BA)", FolderAccess::Others),
    ] {
        assert_eq!(of_folder(sddl, ME), expected, "{sddl}");
    }
    assert!(matches!(of_folder("?", ME), FolderAccess::Unknown(_)));
}
