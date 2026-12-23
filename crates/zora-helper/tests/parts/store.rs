//! Programy na počítači v pamäti: zoznam, čo je nainštalované, a skrytá časť, ktorá nič nespúšťa, iba
//! si poznačí, čo by spustila.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use zora_core::programs::{Added, Day, Entry, Found, Identity, Kind, Program, Programs, load};
use zora_helper::programs::{Ended, Inventory, Launch, Vault, Workshop};
use zora_helper::supply::{Shop, Source};

/// Prvý program má inštalátor Nullsoft, druhý balík MSI.
pub const FIRST: &str = "program.prvy";
pub const SECOND: &str = "program.druhy";

/// Kód, pod ktorým sa zapíše balík MSI.
pub const CODE: &str = "{0A1B2C3D-0000-1111-2222-333344445555}";
/// Kód, ktorý majú všetky verzie toho istého balíka.
pub const FAMILY: &str = "{0A1B2C3D-0000-1111-2222-333344446666}";

/// Obsahy inštalátorov; dlhšie než jedna časť prenosu.
pub fn content(id: &str) -> Vec<u8> {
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

/// Zoznam programov na skúšky, overený v deň [`TODAY`].
pub fn list() -> Vec<Program> {
    whole_list().programs.clone()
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
    load("skuska.json", &text).unwrap()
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
    /// Premenné počítača prepísané kontom. Prvý údaj je, po koľkých otázkach sa objavia.
    pub overridden: (usize, Vec<String>),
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
            overridden: (0, Vec::new()),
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
                    found(CODE, Some(&version), &format!("MsiExec.exe /X{CODE}"))
                } else {
                    let path = format!(r#""C:\Program Files\{folder}\uninstall.exe""#);
                    found(name, Some(&version), &path)
                };
                state.installed.push((name.clone(), found));
                state.folders.push(folder.clone());
            }
            Launch::RemovePackage(code) => {
                state
                    .installed
                    .retain(|(_, found)| found.msi_code() != Some(code));
                state.folders.retain(|folder| folder != "Druhy");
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

    fn free_space(&self, _: &Path) -> Option<u64> {
        self.free
    }
}
