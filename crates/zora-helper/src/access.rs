//! Kto môže zapisovať do priečinka alebo súboru. Rozhoduje sa z textového tvaru zabezpečenia
//! (SDDL), ktorý Windows prečíta z otvoreného deskriptora.
//!
//! Čomu sa tu nerozumie, to sa nikdy nevyhlási za bezpečné.

/// Skupina Administrators a systém: iba tie smú zapisovať záznamy počítača.
const PRIVILEGED: [&str; 2] = ["BA", "SY"];

/// Ďalšie správcovské kontá pri priečinku programu: vstavaný správca, správcovia domény
/// a inštalátor Windows.
const ALSO_ADMINISTRATORS: [&str; 3] = [
    "LA",
    "DA",
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
];

/// Práva, ktorými sa nedá nič zmeniť: čítanie a spustenie súboru, aj v ich všeobecnej podobe.
const HARMLESS: u32 = 0x0012_00A9 | 0xA000_0000;

/// Dvojpísmenové skratky práv.
const RIGHTS: [(&str, u32); 25] = [
    ("GA", 0x1000_0000),
    ("GR", 0x8000_0000),
    ("GW", 0x4000_0000),
    ("GX", 0x2000_0000),
    ("RC", 0x0002_0000),
    ("SD", 0x0001_0000),
    ("WD", 0x0004_0000),
    ("WO", 0x0008_0000),
    ("RP", 0x10),
    ("WP", 0x20),
    ("CC", 0x1),
    ("DC", 0x2),
    ("LC", 0x4),
    ("SW", 0x8),
    ("LO", 0x80),
    ("DT", 0x40),
    ("CR", 0x100),
    ("FA", 0x001F_01FF),
    ("FR", 0x0012_0089),
    ("FW", 0x0012_0116),
    ("FX", 0x0012_00A0),
    ("KA", 0x000F_003F),
    ("KR", 0x0002_0019),
    ("KW", 0x0002_0006),
    ("KX", 0x0002_0019),
];

/// Dedenie: pre súbory, pre priečinky, iba o úroveň, iba pre obsah, zdedené.
const FLAGS: [&str; 5] = ["OI", "CI", "NP", "IO", "ID"];

/// Kto môže zapisovať do priečinka programu, a teda vymeniť `Zora.exe` alebo k nemu niečo pridať.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderAccess {
    /// Iba správcovia.
    OnlyAdministrators,
    /// Okrem správcov iba konto, pod ktorým ZORA beží.
    ThisAccount,
    /// Aj iné bežné kontá. Na to má okno upozorniť.
    Others,
    /// Nedá sa zistiť; text je dôvod.
    Unknown(String),
}

/// Posúdi priečinok programu. `account` je SID konta, pod ktorým ZORA beží.
pub fn of_folder(sddl: &str, account: &str) -> FolderAccess {
    match writers(sddl, false) {
        Err(reason) => FolderAccess::Unknown(reason),
        Ok(mut writers) => {
            writers.retain(|sid| !PRIVILEGED.contains(sid) && !ALSO_ADMINISTRATORS.contains(sid));
            if writers.is_empty() {
                FolderAccess::OnlyAdministrators
            } else if writers.iter().all(|sid| *sid == account) {
                FolderAccess::ThisAccount
            } else {
                FolderAccess::Others
            }
        }
    }
}

/// Či priečinok alebo súbor vlastnia a menia iba správcovia a systém. Ak nie, vráti dôvod.
pub fn is_protected(sddl: &str) -> Result<(), String> {
    if writers(sddl, true)?
        .iter()
        .all(|sid| PRIVILEGED.contains(sid))
    {
        Ok(())
    } else {
        Err("môže ho meniť aj bežné konto".to_owned())
    }
}

/// Všetci, kto môžu niečo zmeniť, vrátane vlastníka: ten si práva vie kedykoľvek pridať. Zákazy sa
/// nepočítajú, výsledok je preto skôr prísnejší. `inherited` pridá práva, ktoré sa priečinka
/// samého netýkajú a platia iba pre nový obsah.
fn writers(sddl: &str, inherited: bool) -> Result<Vec<&str>, String> {
    let unclear = || "zabezpečeniu priečinka ZORA nerozumie".to_owned();
    let (owner, list) = sddl
        .strip_prefix("O:")
        .and_then(|rest| rest.split_once("D:"))
        .ok_or_else(unclear)?;
    let mut writers = vec![owner];
    let Some(start) = list.find('(') else {
        // Prázdny zoznam nedovoľuje nič nikomu, chýbajúci všetko každému. Tu sa nerozlišujú.
        writers.push("WD");
        return Ok(writers);
    };
    let mut rest = &list[start..];
    while !rest.is_empty() {
        let (entry, next) = rest
            .strip_prefix('(')
            .and_then(|rest| rest.split_once(')'))
            .ok_or_else(unclear)?;
        rest = next;
        // Podmienené položky majú viac polí a vnorené zátvorky, tie sa odmietnu.
        let fields: Vec<&str> = entry.split(';').collect();
        let [kind, flags, rights, "", "", sid] = fields[..] else {
            return Err(unclear());
        };
        let flags = pairs(flags).ok_or_else(unclear)?;
        if flags.iter().any(|flag| !FLAGS.contains(flag)) {
            return Err(unclear());
        }
        let only_for_children = flags.contains(&"IO");
        match kind {
            "D" => {}
            "A" if only_for_children && !inherited => {}
            "A" if mask(rights).ok_or_else(unclear)? & !HARMLESS != 0 => writers.push(sid),
            "A" => {}
            _ => return Err(unclear()),
        }
    }
    Ok(writers)
}

fn mask(rights: &str) -> Option<u32> {
    if let Some(number) = rights.strip_prefix("0x") {
        return u32::from_str_radix(number, 16).ok();
    }
    pairs(rights)?.into_iter().try_fold(0, |mask, pair| {
        let known = RIGHTS.iter().find(|(name, _)| *name == pair);
        known.map(|(_, bits)| mask | bits)
    })
}

/// Rozdelí text na dvojice písmen.
fn pairs(text: &str) -> Option<Vec<&str>> {
    let count = text.len().div_ceil(2);
    (0..count).map(|i| text.get(2 * i..2 * i + 2)).collect()
}
