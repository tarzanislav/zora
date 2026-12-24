//! Čo so známym programom po štarte. Zoznamy sú vlastné a zámerne krátke: neznámy program ZORA
//! neodporučí ani vypnúť, ani ponechať.
//!
//! Názov súboru ani údaje v ňom nie sú dôkaz, vymyslieť si ich môže ktokoľvek. Falošné „vypnúť“
//! neublíži. „Ponechať“ podľa výrobcu platí iba pre súbor na mieste, kam zapíše iba správca.

use crate::catalog::Scope;

use super::command::target;
use super::{Program, Source};

/// Čo ZORA o programe hovorí.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Chráni počítač, vypnúť ho ZORA nevie.
    Guarded,
    /// Navrhuje ponechať.
    Keep,
    /// Navrhuje vypnúť.
    Disable,
    /// Nechá to na človeka.
    Undecided,
}

/// Zabezpečenie Windows: názov položky a súbor.
const SECURITY: [&str; 2] = ["securityhealth", "securityhealthsystray.exe"];

/// Začiatky názvov priečinkov, súborov a vydavateľov programov, ktoré chránia počítač.
const GUARDS: &[&str] = &[
    "avast",
    "avg",
    "avira",
    "bitdefender",
    "check point",
    "checkpoint",
    "comodo",
    "crowdstrike",
    "cylance",
    "drweb",
    "doctor web",
    "emsisoft",
    "eset",
    "f-secure",
    "forticlient",
    "fortinet",
    "g data",
    "gdata",
    "kaspersky",
    "malwarebytes",
    "mcafee",
    "norton",
    "panda security",
    "sentinelone",
    "sophos",
    "symantec",
    "trellix",
    "trend micro",
    "webroot",
    "windows defender",
    "withsecure",
];

/// Začiatky názvov a dôvod, prečo program ponechať. Pokračuje po slove „lebo“.
const KEEP: &[(&str, &[&str])] = &[
    (
        "patrí k zvuku, touchpadu, peru alebo grafike a časť zariadenia by bez neho nemusela fungovať",
        &[
            "alps",
            "alpsalpine",
            "amd",
            "conexant",
            "dolby",
            "dts",
            "elan",
            "elantech",
            "intel",
            "nvidia",
            "realtek",
            "synaptics",
            "wacom",
            "waves",
        ],
    ),
    (
        "patrí k tlačiarni alebo skeneru",
        &[
            "brother", "canon", "epson", "hewlett", "hp", "konica", "kyocera", "lexmark", "oki",
            "pantum", "ricoh", "xerox",
        ],
    ),
    (
        "sa ním počítač spravuje na diaľku",
        &[
            "anydesk",
            "dwagent",
            "dwservice",
            "netsupport",
            "realvnc",
            "rustdesk",
            "teamviewer",
            "tightvnc",
            "ultravnc",
            "uvnc",
        ],
    ),
    (
        "sa stará o kópie súborov a tie by sa prestali ukladať",
        &[
            "acronis",
            "backblaze",
            "dropbox",
            "google drive",
            "nextcloud",
            "owncloud",
            "synology",
            "veeam",
        ],
    ),
    (
        "pomáha ovládať počítač tomu, kto to potrebuje",
        &["freedom scientific", "jaws", "nv access", "nvda"],
    ),
];

/// Súbory a dôvod, prečo ich vypnúť. Pokračuje po slove „lebo“.
const DISABLE: &[(&str, &[&str])] = &[
    (
        "prehliadač otvoríš aj bez toho, iba o chvíľu neskôr",
        &[
            "brave.exe",
            "chrome.exe",
            "msedge.exe",
            "opera.exe",
            "vivaldi.exe",
        ],
    ),
    (
        "stačí ho otvoriť, keď ho chceš používať",
        &[
            "battle.net.exe",
            "discord.exe",
            "eadesktop.exe",
            "epicgameslauncher.exe",
            "galaxyclient.exe",
            "ms-teams.exe",
            "skype.exe",
            "spotify.exe",
            "steam.exe",
            "teams.exe",
            "ubisoftconnect.exe",
            "upc.exe",
        ],
    ),
    (
        "iba hľadá novšiu verziu svojho programu; ten si občas aktualizuj sám",
        &[
            "adobearm.exe",
            "googleupdate.exe",
            "jucheck.exe",
            "jusched.exe",
        ],
    ),
];

/// Nástroje Windows, ktorými sa dá spustiť čokoľvek.
const TOOLS: &[&str] = &[
    "cmd.exe",
    "conhost.exe",
    "cscript.exe",
    "explorer.exe",
    "msiexec.exe",
    "mshta.exe",
    "powershell.exe",
    "pwsh.exe",
    "regsvr32.exe",
    "rundll32.exe",
    "wscript.exe",
];

impl Program {
    /// Čo s programom a prečo. Pri nerozhodnutom je dôvod celá veta bez bodky, inak pokračuje po
    /// slove „lebo“.
    pub fn verdict(&self) -> (Verdict, &'static str) {
        let file = target(&self.command);
        let own = self.item.name().to_lowercase();
        let own = [own.as_str(), &file.name];
        let named = |words: &[&str]| self.names(&file.path).any(|name| starts_with(&name, words));
        let updates = || {
            let stem = file.name.strip_suffix(".exe").unwrap_or(&file.name);
            stem.contains("updat")
        };
        let known = DISABLE.iter().find(|(_, files)| files.contains(&own[1]));

        // Program konta sa za ochranu počítača iba vydávať môže; ten vypne aj konto samo.
        if self.item.source().scope() == Scope::Computer
            && (SECURITY.iter().any(|name| own.contains(name)) || named(GUARDS))
        {
            (Verdict::Guarded, "chráni počítač")
        } else if self.is_tool() {
            let why = "spúšťa sa cez nástroj Windows a čo naozaj robí, ZORA nevie";
            (Verdict::Undecided, why)
        } else if own[1] == "onedrive.exe" {
            let why = "ak OneDrive používaš, nechaj ho, inak sa súbory prestanú zálohovať; ak nie, \
                       môžeš ho vypnúť";
            (Verdict::Undecided, why)
        } else if own[1] == "onedrivesetup.exe" {
            (Verdict::Keep, "dokončuje inštaláciu OneDrive v novom konte")
        } else if let Some((why, _)) = KEEP
            .iter()
            .find(|(_, words)| self.installed && named(words))
        {
            (Verdict::Keep, why)
        } else if let Some((why, _)) = known {
            (Verdict::Disable, why)
        } else if updates() {
            (Verdict::Disable, DISABLE[2].0)
        } else if self.installed && file.path.to_lowercase().contains(r":\windows\") {
            (
                Verdict::Keep,
                "je v priečinku Windows, kde bývajú súčasti systému a ovládače",
            )
        } else {
            (Verdict::Undecided, "ZORA tento program nepozná")
        }
    }

    /// Či je to naozaj ikona Zabezpečenia Windows, nie iba niečo s jej názvom.
    pub(super) fn is_windows_security(&self) -> bool {
        self.installed
            && self.item.source() == Source::Computer
            && target(&self.command).name == SECURITY[1]
    }

    /// Či sa spúšťa cez nástroj Windows, takže názov súboru nehovorí nič.
    pub(super) fn is_tool(&self) -> bool {
        TOOLS.contains(&target(&self.command).name.as_str())
    }

    /// Všetko, podľa čoho sa dá spoznať výrobca, malými písmenami.
    fn names(&self, path: &str) -> impl Iterator<Item = String> {
        let parts = path.split(['\\', '/']);
        let texts = parts
            .chain(self.maker.as_deref())
            .chain(self.title.as_deref());
        texts
            .chain([self.item.name()])
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .into_iter()
    }
}

/// Či sa názov začína niektorým zo slov a slovo sa tam aj končí.
fn starts_with(name: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        let rest = name.strip_prefix(word);
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    })
}
