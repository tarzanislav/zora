//! Udalosti Windows: ktoré denníky sa čítajú, čo z nich stojí za riadok a čo znamená.
//!
//! Z udalosti sa berie hlavička a pri vybraných číslach vymenované polia. Text od Windows nie: býva v ňom
//! príkaz, cesta aj meno a je v jazyku počítača. Význam je preto tu, po slovensky.

use crate::output::parse_utc;
use crate::text::Cleaner;

/// Denník udalostí Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    /// Názov vo Windows.
    pub name: &'static str,
    /// Krátky názov v Dohľade.
    pub label: &'static str,
    /// Čísla, ktoré sa zapíšu, aj keď nie sú varovaním ani chybou. Windows ich v jednej otázke znesie asi
    /// dvadsať.
    numbers: &'static [u32],
    /// Zapíše sa všetko.
    all: bool,
}

const fn channel(name: &'static str, label: &'static str, numbers: &'static [u32]) -> Channel {
    Channel {
        name,
        label,
        numbers,
        all: false,
    }
}

/// Všetky sledované denníky. `Security` medzi nimi nie je, bežné konto ho čítať nesmie, a denník
/// Plánovača úloh býva vypnutý, úlohy sú preto iba v snímke.
pub const CHANNELS: [Channel; 13] = [
    channel(
        "System",
        "System",
        &[
            1, 12, 13, 19, 43, 44, 109, 1074, 6005, 6006, 6013, 7036, 7040, 7045,
        ],
    ),
    channel(
        "Application",
        "Application",
        &[
            1001, 1033, 1034, 1035, 1036, 1038, 1040, 1042, 1005, 8194, 10000, 10001, 11707, 11724,
        ],
    ),
    Channel {
        name: "Setup",
        label: "Setup",
        numbers: &[],
        all: true,
    },
    channel(
        "Microsoft-Windows-CodeIntegrity/Operational",
        "CodeIntegrity",
        &[3033, 3034, 3076, 3077, 3089],
    ),
    channel(
        "Microsoft-Windows-AppLocker/MSI and Script",
        "AppLocker",
        &[],
    ),
    channel(
        "Microsoft-Windows-Windows Defender/Operational",
        "Defender",
        &[
            1116, 1117, 1121, 1122, 5000, 5001, 5004, 5007, 5010, 5012, 5013,
        ],
    ),
    channel(
        "Microsoft-Windows-AppXDeploymentServer/Operational",
        "AppX",
        &[400, 854],
    ),
    channel(
        "Microsoft-Windows-GroupPolicy/Operational",
        "Zásady",
        &[8000, 8001, 8004, 8005],
    ),
    Channel {
        name: "Microsoft-Windows-WindowsUpdateClient/Operational",
        label: "Update",
        numbers: &[],
        all: true,
    },
    channel("Microsoft-Windows-Store/Operational", "Obchod", &[]),
    channel("Microsoft-Windows-SmbClient/Connectivity", "SMB", &[]),
    channel("Microsoft-Windows-SmbClient/Security", "SMB zabezp.", &[]),
    channel("Microsoft-Windows-UAC/Operational", "UAC", &[1]),
];

impl Channel {
    /// Otázka pre Windows v jazyku XPath: varovania, chyby a vymenované čísla.
    pub fn question(&self) -> String {
        if self.all {
            return "*".to_owned();
        }
        let numbers = self.numbers.iter();
        let numbers: String = numbers
            .map(|number| format!(" or EventID={number}"))
            .collect();
        format!("*[System[(Level=1 or Level=2 or Level=3{numbers})]]")
    }
}

/// Udalosť, ako ju treba na riadok.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Číslo záznamu v denníku.
    pub record: u64,
    /// Kedy vznikla, v milisekundách od roku 1970.
    pub time: u64,
    /// Kto ju zapísal.
    pub source: String,
    /// Číslo udalosti.
    pub number: u32,
    /// Závažnosť: 1 kritická, 2 chyba, 3 varovanie, ostatné sú informácie.
    pub level: u8,
    /// Pod akým kontom vznikla.
    account: Option<String>,
    /// Polia v poradí, s názvom, ak ho majú.
    fields: Vec<(String, String)>,
}

impl Event {
    /// Prečíta XML od Windows. Čo nemá čakaný tvar, sa nezapíše.
    pub fn parse(xml: &str) -> Option<Self> {
        let system = between(xml, "<System>", "</System>")?;
        let element = |name: &str| {
            let (_, rest) = system.split_once(&format!("<{name}"))?;
            let (_, rest) = rest.split_once('>')?;
            Some(rest.split_once('<')?.0.trim())
        };
        let attribute = |element: &str, name: &str| {
            let (_, rest) = system.split_once(&format!("<{element} "))?;
            let (inside, _) = rest.split_once('>')?;
            quoted(inside, name)
        };
        let level = element("Level").and_then(|level| level.parse().ok());
        Some(Self {
            record: element("EventRecordID")?.parse().ok()?,
            time: parse_utc(&attribute("TimeCreated", "SystemTime")?)?,
            source: attribute("Provider", "Name")?,
            number: element("EventID")?.parse().ok()?,
            level: level.unwrap_or(4),
            account: attribute("Security", "UserID"),
            fields: fields(xml),
        })
    }

    /// Pole podľa názvu, a keď ho zdroj nepomenúva alebo ho nepomenúva tabuľka, podľa poradia.
    fn field(&self, name: &str, index: usize) -> Option<&str> {
        let named = self
            .fields
            .iter()
            .find(|(own, _)| !name.is_empty() && own == name);
        let other = self.fields.get(index);
        let (_, value) = named.or(other.filter(|(own, _)| own.is_empty() || name.is_empty()))?;
        Some(value.trim()).filter(|value| !value.is_empty())
    }

    /// Závažnosť slovom.
    pub fn severity(&self) -> &'static str {
        match self.level {
            1 => "KRITICKÁ",
            2 => "CHYBA",
            3 => "varovanie",
            _ => "udalosť",
        }
    }

    /// Či má riadok ostať aj po výpadku prúdu.
    pub fn is_vital(&self) -> bool {
        matches!(self.level, 1 | 2) || matches!(self.number, 1074 | 1116 | 3077 | 7040 | 7045)
    }

    /// Či Windows práve začal vypínanie alebo reštart.
    pub fn is_shutdown(&self) -> bool {
        matches!(
            (self.source.as_str(), self.number),
            ("User32", 1074) | ("Microsoft-Windows-Kernel-Power", 109)
        )
    }

    /// Text riadka: zdroj, číslo, význam a vybrané polia, bez mien a príkazov.
    pub fn describe(&self, text: &Cleaner) -> String {
        let source = self.source.strip_prefix("Microsoft-Windows-");
        let source = source.unwrap_or(&self.source);
        let mut line = format!("{} {}", text.name(source), self.number);
        let known = meaning(source, self.number);
        if let Some(known) = &known {
            line.push_str(&format!(": {}", known.words));
        }
        let wanted = known.map_or(&[][..], |known| known.fields);
        let values: Vec<String> = wanted
            .iter()
            .filter_map(|(name, index, label)| {
                let value = text.text(self.field(name, *index)?);
                Some(format!("{label}: {value}"))
            })
            .collect();
        if !values.is_empty() {
            line.push_str(&format!(" – {}", values.join(", ")));
        }
        if let Some(account) = self.account.as_deref().and_then(kind_of_account) {
            line.push_str(&format!(" [{account}]"));
        }
        line
    }

    /// Podľa čoho sa pozná opakovanie.
    pub fn sameness(&self) -> String {
        format!("{} {}", self.source, self.number)
    }
}

/// Iba druh konta. Označenie konta človeka by povedalo, ktorý je to počítač.
fn kind_of_account(sid: &str) -> Option<&'static str> {
    Some(match sid {
        "S-1-5-18" => "SYSTEM",
        "S-1-5-19" | "S-1-5-20" => "služba Windows",
        _ if sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-") => "konto",
        _ => return None,
    })
}

/// Polia: názov, poradie v starších udalostiach a slovo pre človeka.
type Fields = &'static [(&'static str, usize, &'static str)];

struct Meaning {
    words: &'static str,
    fields: Fields,
}

/// Čo udalosť znamená. Neznáma má v riadku iba zdroj a číslo.
fn meaning(source: &str, number: u32) -> Option<Meaning> {
    const NONE: Fields = &[];
    const PRODUCT: Fields = &[("", 0, "program"), ("", 1, "verzia"), ("", 3, "výsledok")];
    const PACKAGE: Fields = &[("", 1, "požiadal proces číslo")];
    const FILE: Fields = &[
        ("FileNameBuffer", 1, "súbor"),
        ("ProcessNameBuffer", 3, "spúšťal"),
        ("File Name", 1, "súbor"),
        ("Process Name", 3, "spúšťal"),
    ];
    const THREAT: Fields = &[
        ("Threat Name", 7, "nález"),
        ("Severity Name", 9, "závažnosť"),
        ("Action Name", 30, "čo urobil"),
        ("Process Name", 18, "proces"),
    ];
    const UPDATE: Fields = &[("updateTitle", 0, "aktualizácia"), ("errorCode", 0, "kód")];
    let (words, fields): (_, Fields) = match (source, number) {
        ("Kernel-General", 1) => ("zmenil sa čas počítača", NONE),
        ("Power-Troubleshooter", 1) => ("počítač sa prebudil zo spánku", NONE),
        ("Kernel-General", 12) => ("Windows sa spustil", NONE),
        ("Kernel-General", 13) => ("Windows sa vypína", NONE),
        ("Kernel-Power", 41) => (
            "počítač sa vypol bez riadneho vypnutia (výpadok, pád alebo tlačidlo)",
            &[("BugcheckCode", 0, "kód modrej obrazovky")],
        ),
        ("Kernel-Power", 109) => ("jadro začalo vypnutie", NONE),
        ("UserModePowerService", 12) => ("program zmenil nastavenie napájania", NONE),
        ("User32", 1074) => (
            "niekto požiadal o vypnutie alebo reštart",
            &[
                ("param1", 0, "program"),
                ("param3", 2, "dôvod"),
                ("param4", 3, "kód dôvodu"),
                ("param5", 4, "čo"),
            ],
        ),
        ("EventLog", 6005) => ("denníky udalostí sa spustili", NONE),
        ("EventLog", 6006) => ("denníky udalostí sa zastavili, riadne vypnutie", NONE),
        ("EventLog", 6008) => ("predošlé vypnutie bolo nečakané", NONE),
        ("EventLog", 6013) => ("ako dlho počítač beží, v sekundách", &[("", 4, "čas")]),
        ("WER-SystemErrorReporting", 1001) => ("modrá obrazovka", &[("param1", 0, "kód")]),
        ("Service Control Manager", number) => service(number)?,
        ("Application Error", 1000) => (
            "program spadol",
            &[
                ("AppName", 0, "program"),
                ("AppVersion", 1, "verzia"),
                ("ModuleName", 3, "v súbore"),
                ("ExceptionCode", 6, "kód"),
            ],
        ),
        ("Application Hang", 1002) => (
            "program prestal odpovedať a Windows ho ukončil",
            &[("", 0, "program"), ("", 1, "verzia")],
        ),
        ("Windows Error Reporting", 1001) => (
            "Windows si zapísal chybu programu",
            &[("EventName", 2, "druh"), ("", 5, "program")],
        ),
        ("MsiInstaller", 1033) => ("Windows Installer nainštaloval", PRODUCT),
        ("MsiInstaller", 1034) => ("Windows Installer odinštaloval", PRODUCT),
        ("MsiInstaller", 1035) => ("Windows Installer zmenil", PRODUCT),
        ("MsiInstaller", 1036) => ("Windows Installer aktualizoval", PRODUCT),
        ("MsiInstaller", 1038) => ("inštalácia si žiada reštart", PRODUCT),
        ("MsiInstaller", 1005) => ("Windows Installer reštartuje počítač", PRODUCT),
        ("MsiInstaller", 1040) => ("Windows Installer začal pracovať", PACKAGE),
        ("MsiInstaller", 1042) => ("Windows Installer skončil prácu", PACKAGE),
        ("MsiInstaller", 11707) => ("inštalácia sa podarila", &[("", 0, "správa")]),
        ("MsiInstaller", 11708) => ("inštalácia zlyhala", &[("", 0, "správa")]),
        ("MsiInstaller", 11724) => ("odinštalovanie sa podarilo", &[("", 0, "správa")]),
        ("MsiInstaller", 11725) => ("odinštalovanie zlyhalo", &[("", 0, "správa")]),
        ("RestartManager", 10000) => ("inštalátor ide zatvárať programy", NONE),
        ("RestartManager", 10001) => ("inštalátor prestal zatvárať programy", NONE),
        ("System Restore", 8194) => ("vznikol bod obnovenia", &[("", 1, "opis")]),
        ("System Restore", 8193) => ("bod obnovenia nevznikol", &[("", 1, "opis")]),
        ("Servicing", 1) => ("súčasť Windows sa ide meniť", CBS),
        ("Servicing", 2) => ("súčasť Windows sa zmenila", CBS),
        ("Servicing", 3) => ("zmena súčasti Windows zlyhala", CBS),
        ("Servicing", 4) => ("zmena súčasti Windows čaká na reštart", CBS),
        ("CodeIntegrity", 3077) => ("kontrola aplikácií súbor ZAKÁZALA", FILE),
        ("CodeIntegrity", 3076) => (
            "kontrola aplikácií by súbor zakázala, teraz iba skúša",
            FILE,
        ),
        ("CodeIntegrity", 3033 | 3034) => ("súbor nemá požadovaný podpis", FILE),
        ("CodeIntegrity", 3089) => (
            "podpis súboru z predošlej udalosti",
            &[
                ("PublisherName", 14, "podpísal"),
                ("VerificationError", 20, "výsledok"),
            ],
        ),
        ("AppLocker", 8029) => (
            "skript alebo balík MSI sa ZAKÁZAL",
            &[("FilePath", 1, "súbor")],
        ),
        ("AppLocker", 8028) => (
            "skript alebo balík MSI by sa zakázal",
            &[("FilePath", 1, "súbor")],
        ),
        ("Windows Defender", 1116) => ("antivírus niečo našiel", THREAT),
        ("Windows Defender", 1117) => ("antivírus proti nálezu zakročil", THREAT),
        ("Windows Defender", 1121) => ("pravidlo antivírusu program ZABLOKOVALO", THREAT),
        ("Windows Defender", 1122) => ("pravidlo antivírusu by program zablokovalo", THREAT),
        ("Windows Defender", 5000) => ("priebežná ochrana sa zapla", NONE),
        ("Windows Defender", 5001) => ("priebežná ochrana sa vypla", NONE),
        ("Windows Defender", 5007) => (
            "zmenilo sa nastavenie antivírusu",
            &[("New Value", 3, "nové")],
        ),
        ("AppXDeployment-Server", 400) => (
            "balík aplikácie je spracovaný",
            &[
                ("DeploymentOperation", 0, "úkon"),
                ("PackageFullName", 1, "balík"),
            ],
        ),
        ("AppXDeployment-Server", 401 | 404) => (
            "úkon s balíkom aplikácie zlyhal",
            &[("PackageFullName", 1, "balík"), ("ErrorCode", 2, "kód")],
        ),
        ("GroupPolicy", 8000 | 8004) => ("zásady počítača sa použili", NONE),
        ("GroupPolicy", 8001 | 8005) => ("zásady konta sa použili", NONE),
        ("WindowsUpdateClient", 19) => ("aktualizácia sa nainštalovala", UPDATE),
        ("WindowsUpdateClient", 20) => ("aktualizácia zlyhala", UPDATE),
        ("WindowsUpdateClient", 41) => ("aktualizácia je stiahnutá", UPDATE),
        ("WindowsUpdateClient", 43) => ("aktualizácia sa začala inštalovať", UPDATE),
        ("WindowsUpdateClient", 44) => ("aktualizácia sa začala sťahovať", UPDATE),
        _ => return None,
    };
    Some(Meaning { words, fields })
}

const CBS: Fields = &[
    ("PackageIdentifier", 0, "balík"),
    ("IntendedPackageState", 1, "má byť"),
    ("ErrorCode", 2, "kód"),
    ("Client", 3, "žiadal"),
];

/// Udalosti správcu služieb. Príkaz novej služby sa vynecháva, môže v ňom byť čokoľvek.
fn service(number: u32) -> Option<(&'static str, Fields)> {
    const NAME: Fields = &[("param1", 0, "služba"), ("param2", 1, "kód")];
    Some(match number {
        7036 => (
            "služba zmenila stav",
            &[("param1", 0, "služba"), ("param2", 1, "stav")],
        ),
        7040 => (
            "zmenil sa spôsob spúšťania služby",
            &[
                ("param1", 0, "služba"),
                ("param2", 1, "z"),
                ("param3", 2, "na"),
                ("param4", 3, "názov"),
            ],
        ),
        7045 => (
            "pribudla služba",
            &[
                ("ServiceName", 0, "služba"),
                ("ServiceType", 2, "druh"),
                ("StartType", 3, "spúšťa sa"),
            ],
        ),
        7000 => ("služba sa nespustila", NAME),
        7001 => ("službu zdržala iná, od ktorej závisí", NAME),
        7009 | 7011 => (
            "služba neodpovedala včas",
            &[("param2", 1, "služba"), ("param1", 0, "ms")],
        ),
        7022 => ("služba ostala visieť pri spúšťaní", NAME),
        7023 | 7024 => ("služba skončila s chybou", NAME),
        7026 => ("ovládače pri štarte sa nenačítali", NAME),
        7030 => ("služba chce okno, Windows jej ho nedovolí", NAME),
        7031 | 7034 => (
            "služba nečakane skončila",
            &[("param1", 0, "služba"), ("param2", 1, "koľkýkrát")],
        ),
        7032 => ("obnova služby po páde sa nepodarila", NAME),
        _ => return None,
    })
}

/// Všetky polia udalosti v poradí. Staršie zdroje ich nepomenúvajú, niektoré novšie majú namiesto
/// `EventData` vlastné prvky v `UserData`.
fn fields(xml: &str) -> Vec<(String, String)> {
    /// Viac ich žiadna známa udalosť nemá.
    const MAX: usize = 64;
    if let Some(data) = between(xml, "<EventData", "</EventData>") {
        let parts = data.split("<Data").skip(1).take(MAX);
        return parts
            .filter_map(|part| {
                let (inside, rest) = part.split_once('>')?;
                let name = quoted(inside, "Name").unwrap_or_default();
                let empty = inside.ends_with('/');
                let value = if empty {
                    ""
                } else {
                    rest.split_once("</Data>")?.0
                };
                Some((name, unescape(value)))
            })
            .collect();
    }
    let Some(data) = between(xml, "<UserData>", "</UserData>") else {
        return Vec::new();
    };
    // Iba prvky, v ktorých je priamo text.
    let parts = data.split('<').skip(1).take(4 * MAX);
    parts
        .filter_map(|part| {
            let (name, value) = part.split_once('>')?;
            let name = name.split_whitespace().next()?;
            let simple = !name.starts_with('/') && !name.ends_with('/') && !value.trim().is_empty();
            simple.then(|| (name.to_owned(), unescape(value)))
        })
        .take(MAX)
        .collect()
}

/// Text medzi prvým `start` a najbližším `end` za ním.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(start)?;
    Some(rest.split_once(end)?.0)
}

/// Hodnota atribútu; Windows používa oba druhy úvodzoviek.
fn quoted(inside: &str, name: &str) -> Option<String> {
    let mut rest = inside;
    loop {
        let (before, after) = rest.split_once(&format!("{name}="))?;
        // Celý názov, nie koniec iného.
        if before.is_empty() || before.ends_with(char::is_whitespace) {
            let quote = after
                .chars()
                .next()
                .filter(|quote| "'\"".contains(*quote))?;
            return Some(unescape(after[1..].split_once(quote)?.0));
        }
        rest = after;
    }
}

/// Znaky, ktoré XML zapisuje inak.
pub fn unescape(text: &str) -> String {
    let pairs = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
    ];
    let text = pairs
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to));
    text.replace("&amp;", "&")
}
