//! Programy na počítači v pamäti: zoznam, čo je nainštalované, a skrytá časť, ktorá nič nespúšťa, iba
//! si poznačí, čo by spustila.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use zora_core::programs::{
    Added, Authority, Day, Entry, Evidence, Found, Identity, Kind, Package, Program, Programs,
    Signature, embedded, load,
};
use zora_helper::programs::{Ended, Inventory, Launch, Vault, Workshop};
use zora_helper::supply::{Shop, Source};

/// Prvý program má inštalátor Nullsoft, druhý balík MSI. Chrome má namiesto odtlačku pravidlá.
pub const FIRST: &str = "program.prvy";
pub const SECOND: &str = "program.druhy";
pub const CHROME: &str = "program.chrome";

/// Kód, pod ktorým sa zapíše balík MSI.
pub const CODE: &str = "{0A1B2C3D-0000-1111-2222-333344445555}";
/// Kód, ktorý majú všetky verzie toho istého balíka.
pub const FAMILY: &str = "{0A1B2C3D-0000-1111-2222-333344446666}";

/// Verzia Chrome, ktorá je práve na serveri, a kód jej balíka.
pub const NEWEST: &str = "160.0.8200.2";
pub const CHROME_CODE: &str = "{7A1B2C3D-0000-1111-2222-333344445555}";

/// Obsahy inštalátorov; dlhšie než jedna časť prenosu.
pub fn content(id: &str) -> Vec<u8> {
    if id == CHROME {
        return signed(&[]);
    }
    let start = if id == FIRST { 7 } else { 11 };
    (0..150_000_u32 + start).map(|i| (i % 251) as u8).collect()
}

/// Odtlačok na skúšky. Pravý počíta Windows; tu stačí, že iný obsah má iný.
pub fn digest(content: &[u8]) -> String {
    let part = |seed: u64| {
        content
            .iter()
            .fold(seed ^ 0xCBF2_9CE4_8422_2325, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3)
            })
    };
    (1..5).map(|seed| format!("{:016x}", part(seed))).collect()
}

/// Balík Chrome na skúšky. Čo by na ňom zistil Windows, má napísané na začiatku, každý údaj na svojom
/// riadku; `changes` určí iný obsah niektorých.
pub fn signed(changes: &[(usize, &str)]) -> Vec<u8> {
    let chrome = chrome();
    let latest = chrome.latest.as_ref().unwrap();
    let signer = chrome.signer.as_deref().unwrap();
    let family = chrome.installed.upgrade_code.as_deref().unwrap();
    let mut lines = [
        signer,
        signer,
        &latest.authority,
        &latest.authority,
        CHROME_CODE,
        family,
        &latest.product,
        &latest.manufacturer,
        NEWEST,
        "x64;1033",
    ];
    for (line, text) in changes {
        lines[*line] = text;
    }
    let mut content = lines.join("\n").into_bytes();
    content.resize(170_003, 0);
    // Prázdna značka (dĺžka nula) na konci súboru, v čítacom okne inštalátora, ako má pravý Chrome.
    let end = content.len() - 4;
    content[end - 14..end].copy_from_slice(b"Gact2.0Omaha\0\0");
    content
}

/// Takýto balík ako dôkaz.
struct Signed(Vec<u8>);

impl Signed {
    fn line(&self, number: usize) -> String {
        let line = self.0.split(|byte| *byte == b'\n').nth(number);
        String::from_utf8_lossy(line.unwrap_or_default()).into_owned()
    }

    fn authority(&self, line: usize) -> Authority {
        Authority {
            name: "Autorita".to_owned(),
            key: self.line(line),
        }
    }
}

impl Evidence for Signed {
    fn size(&self) -> Result<u64, String> {
        Ok(self.0.len() as u64)
    }

    fn signature(&self) -> Result<Signature, String> {
        if self.line(0).is_empty() {
            return Err("súbor nie je podpísaný".to_owned());
        }
        Ok(Signature {
            name: self.line(0),
            organization: self.line(1),
            issuers: vec![self.authority(2)],
            stamp_issuers: vec![self.authority(3)],
        })
    }

    fn content(&self) -> Result<Box<dyn Read + '_>, String> {
        Ok(Box::new(&self.0[..]))
    }

    fn signature_stream(&self) -> Result<Vec<u8>, String> {
        // Prúd podpisu s prázdnou značkou, akú má pravý inštalátor.
        Ok(b"podpis...Gact2.0Omaha\0\0...".to_vec())
    }

    fn package(&self) -> Result<Package, String> {
        Ok(Package {
            code: self.line(4),
            upgrade_code: self.line(5),
            product: self.line(6),
            manufacturer: self.line(7),
            version: self.line(8),
            platform: self.line(9),
        })
    }
}

/// Zoznam programov na skúšky, overený v deň [`TODAY`], bez Chrome.
pub fn list() -> Vec<Program> {
    whole_list().programs[..2].to_vec()
}

/// Chrome zo zabudovaného zoznamu, iba súbor má kratší.
pub fn chrome() -> Program {
    let all = embedded().unwrap().programs;
    let mut chrome = all.into_iter().find(|p| p.id == CHROME).unwrap();
    chrome.verified = TODAY;
    chrome.size = 170_000;
    chrome.latest.as_mut().unwrap().sizes = [100_000, 300_000];
    chrome
}

/// To isté aj s číslom zoznamu [`NUMBER`].
pub fn whole_list() -> &'static Programs {
    static LIST: LazyLock<Programs> = LazyLock::new(make_list);
    &LIST
}

pub const NUMBER: u32 = 5;

fn make_list() -> Programs {
    let program = |id: &str, name: &str, kind: &str, parameters: &str, uninstall: &str| {
        let content = content(id);
        let installed = match kind {
            "msi" => format!(r#""key": "{CODE}", "upgrade_code": "{FAMILY}""#),
            _ => r#""key": null"#.to_owned(),
        };
        format!(
            r#"{{ "id": "{id}", "name": "{name}", "publisher": "Vydavateľ {name}",
            "license": "MIT", "website": "https://www.example.com/", "description": "Na skúšku.",
            "side_effect": "Žiadny.", "section": "Nástroje", "version": "26.1",
            "verified": "2026-12-23", "url": "https://www.example.com/{name}", "size": {},
            "disk": 3, "sha256": "{}",
            "kind": "{kind}", "parameters": "{parameters}", "uninstall": {uninstall},
            "folder": "{name}", "installed": {{ {installed}, "name": "{name}" }},
            "updates_itself": false, "minutes": 5, "signer": null }}"#,
            content.len(),
            digest(&content)
        )
    };
    let target = r#"INSTALLDIR=\"{target}\""#;
    let text = format!(
        r#"{{ "format": 1, "number": {NUMBER}, "programs": [{}, {}] }}"#,
        program(FIRST, "Prvy", "nullsoft", "/S /D={target}", r#""/S""#),
        program(SECOND, "Druhy", "msi", target, "null")
    );
    let mut list = load("skuska.json", &text).unwrap();
    list.programs.push(chrome());
    list
}

pub const TODAY: Day = Day(20810);

/// Čo sa v obchode v pamäti stalo a ako sa má správať.
pub struct State {
    pub today: Day,
    /// Nainštalované programy: zobrazovaný názov a údaje.
    pub installed: Vec<(String, Found)>,
    pub added: BTreeMap<String, Added>,
    /// Neprázdne priečinky v `Program Files`.
    pub folders: Vec<String>,
    /// Čo sa človeka opýtalo okienko a čo odpovedal.
    pub questions: Vec<String>,
    pub answer: Result<bool, String>,
    /// Či práve inštaluje iná ZORA.
    pub busy: bool,
    /// Najvyššie číslo zoznamu, s akým sa už inštalovalo.
    pub newest_list: Result<u32, String>,
    /// Spustené programy a ich príkazové riadky.
    pub launched: Vec<String>,
    /// Ako sa spustený program skončí a ktorú verziu nainštaluje; prázdna je tá zo zoznamu.
    pub ended: Ended,
    pub version: Option<String>,
    /// Chránené priečinky, ktoré práve sú.
    pub vaults: usize,
    pub broken_disk: bool,
    /// Balíky so spoločným kódom [`FAMILY`], ako ich pozná Windows Installer: ich vlastné kódy.
    pub related: Vec<String>,
    /// Kódy balíkov, o ktorých má zápis Windows Installera konto.
    pub in_account: Vec<String>,
    /// Premenné počítača prepísané kontom. Prvý údaj je, po koľkých otázkach sa objavia.
    pub overridden: (usize, Vec<String>),
    /// Čo sa stane po každej inštalácii.
    pub after: Option<Box<dyn Fn() + Send>>,
}

/// Kópie zdieľajú ten istý počítač.
#[derive(Clone)]
pub struct Store(Arc<Mutex<State>>);

impl Default for Store {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            today: TODAY,
            installed: Vec::new(),
            added: BTreeMap::new(),
            folders: Vec::new(),
            questions: Vec::new(),
            answer: Ok(true),
            busy: false,
            newest_list: Ok(0),
            launched: Vec::new(),
            ended: Ended::Code(0),
            version: Some("26.1.0".to_owned()),
            vaults: 0,
            broken_disk: false,
            related: Vec::new(),
            in_account: Vec::new(),
            overridden: (0, Vec::new()),
            after: None,
        })))
    }
}

/// Údaje o nainštalovanom programe.
pub fn found(key: &str, version: Option<&str>, uninstall: &str) -> Found {
    Found {
        entry: Some(Entry {
            key: key.to_owned(),
            wow64: false,
        }),
        version: version.map(ToOwned::to_owned),
        uninstall: Some(uninstall.to_owned()),
        location: None,
        msi: key.starts_with('{'),
    }
}

impl Store {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// Program, ktorý nainštaloval niekto iný.
    pub fn put(&self, name: &str, version: &str) {
        let found = found(name, Some(version), "");
        self.state().installed.push((name.to_owned(), found));
    }

    pub fn shop<'a>(&'a self, programs: &'a [Program], source: &'a dyn Source) -> Shop<'a> {
        Shop {
            programs,
            inventory: self,
            source,
            today: self.state().today,
        }
    }
}

impl Inventory for Store {
    fn find(&self, identity: &Identity) -> Result<Option<Found>, String> {
        let state = self.state();
        let key = |found: &Found| found.entry.as_ref().map(|entry| entry.key.clone());
        let related = (state.related.iter()).filter(|_| identity.upgrade_code.is_some());
        let codes: Vec<&String> = identity.key.iter().chain(related).collect();
        let mut all = state.installed.iter();
        let found = (codes.iter())
            .find_map(|code| {
                let mut all = state.installed.iter();
                all.find(|(_, found)| key(found).as_ref() == Some(*code))
            })
            .or_else(|| all.find(|(name, _)| identity.matches("", Some(name))));
        Ok(found.map(|(_, found)| found.clone()))
    }

    fn entry(&self, entry: &Entry) -> Result<Option<Found>, String> {
        let state = self.state();
        let mut all = state.installed.iter();
        let found = all.find(|(_, found)| found.entry.as_ref() == Some(entry));
        Ok(found.map(|(_, found)| found.clone()))
    }

    fn added(&self) -> Result<Vec<(String, Added)>, String> {
        let added = self.state().added.clone();
        Ok(added.into_iter().collect())
    }

    fn roots(&self) -> Result<Vec<String>, String> {
        Ok(vec![
            r"C:\Program Files".to_owned(),
            r"C:\Program Files (x86)".to_owned(),
        ])
    }

    fn overridden(&self) -> Result<Vec<String>, String> {
        let mut state = self.state();
        if state.overridden.0 > 0 {
            state.overridden.0 -= 1;
            return Ok(Vec::new());
        }
        Ok(state.overridden.1.clone())
    }

    fn is_in_account(&self, identity: &Identity) -> Result<bool, String> {
        let own = [&identity.key, &identity.upgrade_code];
        let state = self.state();
        let mut codes = state.in_account.iter();
        Ok(codes.any(|code| own.contains(&&Some(code.clone()))))
    }

    fn is_used(&self, folder: &str) -> Result<bool, String> {
        Ok(self.state().folders.iter().any(|used| used == folder))
    }
}

impl Workshop for Store {
    fn today(&self) -> Day {
        self.state().today
    }

    fn confirm(&mut self, text: &str) -> Result<bool, String> {
        let mut state = self.state();
        state.questions.push(text.to_owned());
        state.answer.clone()
    }

    fn open(&mut self) -> Result<(), String> {
        if self.state().busy {
            return Err("inštaluje iná ZORA".to_owned());
        }
        Ok(())
    }

    fn newest_list(&self) -> Result<u32, String> {
        self.state().newest_list.clone()
    }

    fn remember_list(&mut self, number: u32) -> Result<(), String> {
        self.state().newest_list = Ok(number);
        Ok(())
    }

    fn note(&mut self, id: &str, added: Option<&Added>) -> Result<(), String> {
        let mut state = self.state();
        match added {
            // Prejde textom, tak ako v registri.
            Some(added) => {
                let added = Added::from_json(&added.to_json()?)?;
                state.added.insert(id.to_owned(), added);
            }
            None => {
                state.added.remove(id);
            }
        }
        Ok(())
    }

    fn vault(&mut self) -> Result<Box<dyn Vault>, String> {
        self.state().vaults += 1;
        Ok(Box::new(Folder {
            store: self.clone(),
            content: None,
        }))
    }
}

struct Folder {
    store: Store,
    content: Option<Vec<u8>>,
}

impl Drop for Folder {
    fn drop(&mut self) {
        self.store.state().vaults -= 1;
    }
}

impl Folder {
    fn signed(&self) -> Result<Signed, String> {
        Ok(Signed(self.content.clone().ok_or("chýba súbor")?))
    }
}

impl Evidence for Folder {
    fn size(&self) -> Result<u64, String> {
        self.signed()?.size()
    }

    fn signature(&self) -> Result<Signature, String> {
        self.signed()?.signature()
    }

    fn content(&self) -> Result<Box<dyn Read + '_>, String> {
        Ok(Box::new(self.content.as_deref().ok_or("chýba súbor")?))
    }

    fn signature_stream(&self) -> Result<Vec<u8>, String> {
        self.signed()?.signature_stream()
    }

    fn package(&self) -> Result<Package, String> {
        self.signed()?.package()
    }
}

impl Vault for Folder {
    fn create(&mut self, _: &str) -> Result<(), String> {
        self.content = Some(Vec::new());
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.store.state().broken_disk {
            return Err("disk je plný".to_owned());
        }
        self.content.as_mut().ok_or("chýba súbor")?.extend(bytes);
        Ok(())
    }

    fn seal(&mut self) -> Result<String, String> {
        Ok(digest(self.content.as_deref().ok_or("chýba súbor")?))
    }

    fn run(&mut self, launch: &Launch<'_>, _: Duration) -> Result<Ended, String> {
        let mut state = self.store.state();
        let (_, line) = launch.command("SUBOR", r"C:\Program Files", "SYSTEM");
        state.launched.push(line);
        let ended = state.ended;
        let good = matches!(ended, Ended::Code(0 | 3010));
        let Some(version) = state.version.clone().filter(|_| good) else {
            return Ok(ended);
        };
        match launch {
            Launch::Install(program) => {
                let (name, folder) = (&program.name, &program.folder);
                let version = Some(version).filter(|version| !version.is_empty());
                let version = version.unwrap_or_else(|| program.version.clone());
                let found = if program.kind == Kind::Msi {
                    let code = program.installed.key.as_deref().unwrap();
                    found(code, Some(&version), &format!("MsiExec.exe /X{code}"))
                } else {
                    let path = format!(r#""C:\Program Files\{folder}\uninstall.exe""#);
                    found(name, Some(&version), &path)
                };
                state.installed.push((name.clone(), found));
                state.folders.push(folder.clone());
                if let Some(after) = &state.after {
                    after();
                }
            }
            Launch::RemovePackage(code) => {
                state
                    .installed
                    .retain(|(_, found)| found.msi_code() != Some(code));
                let own = CODE.contains(code.as_str());
                let gone = if own { "Druhy" } else { r"Google\Chrome" };
                state.folders.retain(|folder| folder != gone);
            }
            Launch::Remove { path, .. } => {
                state.installed.retain(|(_, found)| {
                    let command = found.uninstall.as_deref().unwrap_or_default();
                    !command.contains(path.as_str())
                });
                let parts: Vec<&str> = path.split('\\').collect();
                state.folders.retain(|folder| folder != parts[2]);
            }
        }
        Ok(ended)
    }
}

/// Server vydavateľa: čo pošle namiesto pravého obsahu.
#[derive(Default)]
pub struct Server {
    pub sends: BTreeMap<String, Vec<u8>>,
    /// Voľné miesto na disku.
    pub free: Option<u64>,
    pub asked: Mutex<Vec<String>>,
}

impl Source for Server {
    fn download(
        &self,
        program: &Program,
        file: &mut File,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), String> {
        self.asked.lock().unwrap().push(program.id.clone());
        let right = content(&program.id);
        let mut left = &self.sends.get(&program.id).unwrap_or(&right)[..];
        let mut received = 0;
        while !left.is_empty() {
            let (part, rest) = left.split_at(left.len().min(10_000));
            left = rest;
            received += part.len() as u64;
            file.write_all(part).map_err(|error| error.to_string())?;
            if !progress(received) {
                return Err("zrušené".to_owned());
            }
        }
        Ok(())
    }

    fn hold(&self, path: &Path) -> io::Result<File> {
        File::open(path)
    }

    fn sha256(&self, file: &mut File) -> io::Result<String> {
        let mut content = Vec::new();
        file.read_to_end(&mut content)?;
        Ok(digest(&content))
    }

    fn verify(&self, program: &Program, file: &File, _: &Path) -> Result<Program, String> {
        // Prečítaný ostane na konci, rovnako ako po overení vo Windows.
        let mut content = Vec::new();
        let mut file = file;
        file.read_to_end(&mut content)
            .map_err(|error| error.to_string())?;
        program.verify(&Signed(content))
    }

    fn free_space(&self, _: &Path) -> Option<u64> {
        self.free
    }
}
