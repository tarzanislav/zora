//! Dohľad na skutočnom Windows. Všetko iba číta; čo sa z toho zapíše, rozhodujú ostatné časti.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use zora_core::apps::{App, Packages, Removed};
use zora_core::catalog::{Hive, Scope};
use zora_core::comparison::Moment;
use zora_core::describe::Words;
use zora_core::programs::Added;
use zora_helper::{Folder, Records};
use zora_win::records::{ComputerRecords, ProgramRecords};
use zora_win::watch::{self, Open, Subscription};
use zora_win::{computer, measure};

use crate::compare::{Goal, Own, own};
use crate::events::{Channel, Event};
use crate::processes::Running;
use crate::snapshot::{
    Area, Fact, Facts, MAX_FACTS, apps, choices, registry_key, service, settings, startup,
};
use crate::text::Cleaner;
use crate::watch::{Load, Opened, Usage, World};

/// Ako dlho smie okno mlčať, kým to stojí za riadok.
const SILENCE: Duration = Duration::from_secs(2);
/// Najviac hodnôt v jednom koreni politík.
const MAX_VALUES: usize = 2000;

/// Kde sú politiky a čo sa dokončí po reštarte alebo prihlásení. Zapíše sa iba názov, druh a dĺžka.
const POLICIES: [(Hive, &str); 7] = [
    (Hive::LocalMachine, r"SOFTWARE\Policies"),
    (Hive::CurrentUser, r"Software\Policies"),
    (
        Hive::LocalMachine,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies",
    ),
    (
        Hive::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\Policies",
    ),
    (
        Hive::LocalMachine,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
    ),
    (
        Hive::LocalMachine,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
    ),
    (
        Hive::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
    ),
];

/// Počítač, na ktorom Dohľad beží.
pub struct ThisWorld<'a> {
    words: Words<'a>,
    apps: &'a [App],
    packages: &'a dyn Packages,
    text: Cleaner,
    data: PathBuf,
    /// Súbor, z ktorého beží ZORA aj Dohľad, a jeho názov.
    program: Option<PathBuf>,
    name: String,
    open: HashMap<u32, Open>,
    channels: HashMap<&'static str, Subscription>,
    /// Bežiace služby z posledného čítania služieb.
    running: Option<Facts>,
}

impl<'a> ThisWorld<'a> {
    /// `data` je priečinok ZORY v profile konta, `own` číslo Dohľadu.
    pub fn new(
        words: Words<'a>,
        apps: &'a [App],
        packages: &'a dyn Packages,
        text: Cleaner,
        data: PathBuf,
        own: u32,
    ) -> Self {
        // Rovnakou otázkou ako pri ostatných procesoch, aby sa cesty dali porovnať.
        let program = Open::new(own).ok().and_then(|own| own.file());
        let name = program.as_deref().and_then(|program| program.file_name());
        let name = name.map(|name| name.to_string_lossy().into_owned());
        Self {
            words,
            apps,
            packages,
            text,
            data,
            program,
            name: name.unwrap_or_default(),
            open: HashMap::new(),
            channels: HashMap::new(),
            running: None,
        }
    }

    fn is_program(&self, open: &Open) -> Option<bool> {
        let own = self.program.as_ref()?.to_string_lossy().to_lowercase();
        Some(open.file()?.to_string_lossy().to_lowercase() == own)
    }

    fn policies(&self) -> Result<Facts, String> {
        let mut facts = Facts::new();
        for (hive, root) in POLICIES {
            let (values, _) = watch::values(hive, root, MAX_VALUES).map_err(text)?;
            for value in values {
                let key = match value.key.as_str() {
                    "" => root.to_owned(),
                    key => format!(r"{root}\{key}"),
                };
                let path = registry_key(hive, &key, &value.name);
                let place = path.to_lowercase();
                // Tie, ktoré pozná katalóg, sú medzi miestami volieb aj s významom.
                if !choices(self.words.catalog, Area::Settings, &place).is_empty() {
                    continue;
                }
                let about = format!("{}, {} B", value.kind, value.size);
                let fact = Fact {
                    trace: value.trace,
                    ..Fact::new(self.text.path(&path), about)
                };
                facts.insert(place, fact);
            }
        }
        Ok(facts)
    }

    fn services(&mut self) -> Result<Facts, String> {
        let (mut starts, mut running) = (Facts::new(), Facts::new());
        for own in watch::services().map_err(text)? {
            let [(key, start), (_, run)] = service(&self.text, &own.name, own.start, own.running);
            starts.insert(key.clone(), start);
            running.insert(key, run);
        }
        self.running = Some(running);
        Ok(starts)
    }

    fn programs(&self) -> Result<Facts, String> {
        let programs = watch::installed().map_err(text)?;
        let fact = |program: watch::Listed| {
            let version = program.version.as_deref().unwrap_or("bez verzie");
            // Verzia vyzerá ako adresa, preto má iba skrátenie a pevné znaky.
            let known = |c: &char| c.is_alphanumeric() || ".-_+ ".contains(*c);
            let version: String = version.chars().filter(known).take(40).collect();
            let label = format!("program {}", self.text.name(&program.name));
            (program.key.to_lowercase(), Fact::new(label, version))
        };
        Ok(programs.into_iter().map(fact).collect())
    }

    fn drives(&self) -> Result<Facts, String> {
        let letters = watch::subkeys(Hive::CurrentUser, "Network").map_err(text)?;
        let letters = letters.into_iter().filter(|name| name.chars().count() == 1);
        let fact = |letter: String| {
            let letter = letter.to_uppercase();
            let label = format!("sieťový disk {letter}");
            (letter, Fact::new(label, "pripojený po prihlásení"))
        };
        Ok(letters.map(fact).collect())
    }

    fn tasks(&self) -> Result<Facts, String> {
        let tasks = watch::tasks().map_err(text)?;
        let fact = |task: watch::Task| {
            let label = format!("úloha {}", self.text.path(&task.path));
            let on = if task.on { "zapnutá" } else { "vypnutá" };
            (task.path.to_lowercase(), Fact::new(label, on))
        };
        Ok(tasks.into_iter().map(fact).collect())
    }

    fn computer(&self) -> Facts {
        let known = |state: Option<bool>, yes: &str, no: &str| match state {
            Some(true) => yes.to_owned(),
            Some(false) => no.to_owned(),
            None => "nezistené".to_owned(),
        };
        let windows = computer::windows().rows().into_iter();
        let windows = windows.filter(|(name, _)| *name == "Windows");
        let windows = windows.map(|(_, value)| value).next().unwrap_or_default();
        let plan = watch::power_plan().unwrap_or_else(|| "nezistený".to_owned());
        let zone = self.program.as_deref().and_then(watch::zone);
        let zone = zone.map_or_else(|| "žiadna".to_owned(), |zone| format!("zóna {zone}"));
        [
            ("Windows", windows),
            ("plán napájania", plan),
            (
                "čaká na reštart",
                known(watch::waits_for_restart(), "áno", "nie"),
            ),
            (
                "súbory čakajú na výmenu po reštarte",
                known(watch::has_pending_renames(), "áno", "nie"),
            ),
            ("Smart App Control", watch::smart_app_control().to_owned()),
            (
                "ochrana systému pre body obnovenia",
                known(watch::is_protected(), "zapnutá", "vypnutá"),
            ),
            ("značka internetu na Zora.exe", zone),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Fact::new(name, self.text.text(&value))))
        .collect()
    }

    fn records(&self) -> Vec<Own> {
        let account = Folder::new(self.data.clone());
        let computer = ComputerRecords::default();
        let all: [&dyn Records; 2] = [&account, &computer];
        let mut found = Vec::new();
        for records in all {
            let mut numbers = records.numbers().unwrap_or_default();
            numbers.sort_unstable();
            // Práve písaný alebo poškodený záznam sa preskočí, prečíta ho ďalšia snímka.
            let read = numbers
                .into_iter()
                .filter_map(|number| records.load(number).ok());
            found.extend(read.flat_map(own));
        }
        let programs = ProgramRecords::default().all().unwrap_or_default();
        found.extend(programs.into_iter().filter_map(|(id, record)| {
            let entry = Added::from_json(&record).ok()?.entry?;
            let list = if entry.wow64 { "hklm32" } else { "hklm" };
            let key = format!(r"{list}\{}", entry.key.to_lowercase());
            Some(Own {
                choice: id,
                place: Some((Area::Programs, key)),
                after: Goal::Present,
                before: Goal::Gone,
            })
        }));
        let removed = Removed::new(&self.data).items().unwrap_or_default();
        found.extend(removed.into_iter().filter_map(|item| {
            let app = self.apps.iter().find(|app| app.family == item.family)?;
            Some(Own {
                choice: app.id.clone(),
                place: Some((Area::Apps, app.family.to_lowercase())),
                after: Goal::Gone,
                before: Goal::Present,
            })
        }));
        found
    }
}

impl World for ThisWorld<'_> {
    fn now(&self) -> Moment {
        measure::now()
    }

    fn processes(&mut self) -> Result<Vec<Running>, String> {
        let list = watch::processes().map_err(text)?.into_iter();
        let running = list.map(|process| Running {
            id: process.id,
            parent: process.parent,
            name: process.name,
        });
        Ok(running.collect())
    }

    fn may_be_zora(&self, name: &str) -> bool {
        name.eq_ignore_ascii_case(&self.name)
    }

    fn open(&mut self, id: u32, name: &str) -> Opened {
        // Skrytú časť by Windows bežnému kontu nemusel otvoriť, vtedy rozhodne názov.
        let same_name = self.may_be_zora(name);
        let Ok(open) = Open::new(id) else {
            return Opened {
                is_zora: same_name,
                elevated: None,
            };
        };
        let opened = Opened {
            is_zora: self.is_program(&open).unwrap_or(same_name),
            elevated: open.is_elevated(),
        };
        self.open.insert(id, open);
        opened
    }

    fn close(&mut self, id: u32) -> Option<u32> {
        self.open.remove(&id)?.code()
    }

    fn usage(&mut self, id: u32) -> Option<Usage> {
        let usage = match self.open.get(&id) {
            Some(open) => open.usage(),
            None => Open::new(id).ok()?.usage(),
        }?;
        Some(Usage {
            cpu: usage.cpu,
            memory: usage.memory,
            written: usage.written,
        })
    }

    fn responds(&mut self, id: u32) -> Option<bool> {
        watch::responds(id, SILENCE)
    }

    fn load(&mut self) -> Option<Load> {
        watch::load().map(|load| Load {
            total: load.total,
            idle: load.idle,
            free_memory: load.free_memory,
        })
    }

    fn free_space(&mut self) -> Option<u64> {
        watch::windows_disk()
    }

    fn read(&mut self, area: Area) -> Result<Facts, String> {
        let mut facts = match area {
            Area::Settings => settings(&self.words, &self.text),
            Area::Services => self.services()?,
            Area::Running => match self.running.take() {
                Some(running) => running,
                None => {
                    self.services()?;
                    self.running.take().unwrap_or_default()
                }
            },
            Area::Policies => self.policies()?,
            Area::Startup => {
                let found = zora_win::startup::list(&[Scope::Account, Scope::Computer], false);
                startup(&self.text, &found)
            }
            Area::Programs => self.programs()?,
            Area::Apps => apps(self.apps, |family| {
                self.packages.find(family).map(|found| found.is_some())
            })?,
            Area::Drives => self.drives()?,
            Area::Tasks => self.tasks()?,
            Area::Computer => self.computer(),
        };
        while facts.len() > MAX_FACTS {
            facts.pop_last();
        }
        Ok(facts)
    }

    fn own(&mut self) -> Vec<Own> {
        self.records()
    }

    fn subscribe(&mut self, channel: &'static Channel) -> Result<(), String> {
        let subscription = watch::subscribe(channel.name, &channel.question()).map_err(text)?;
        self.channels.insert(channel.name, subscription);
        Ok(())
    }

    fn history(
        &mut self,
        channel: &Channel,
        max: usize,
        wanted: &dyn Fn(&Event) -> bool,
    ) -> Vec<Event> {
        // Udalosť, ktorej tvar Dohľad nepozná, hľadanie nezastaví.
        let wanted = |xml: &str| Event::parse(xml).is_none_or(|event| wanted(&event));
        let found = watch::history(channel.name, &channel.question(), max, wanted);
        let found = found.unwrap_or_default();
        found.iter().filter_map(|xml| Event::parse(xml)).collect()
    }

    fn events(&mut self, channel: &'static Channel, max: usize) -> Vec<Event> {
        let Some(subscription) = self.channels.get_mut(channel.name) else {
            return Vec::new();
        };
        let found = subscription.take(max).unwrap_or_default();
        found.iter().filter_map(|xml| Event::parse(xml)).collect()
    }
}

fn text(error: impl ToString) -> String {
    error.to_string()
}
