//! Spojenie okna s počítačom. Mimo Windows sa okno dá preložiť, ale nič nevie zistiť ani zmeniť.

use zora_core::apps::App;
use zora_core::audit::Page;
use zora_core::catalog::{Catalog, Setting};
use zora_core::computer::Computer;
use zora_core::drive::{Form, fill};
use zora_core::programs::Programs;
use zora_core::secret::Secret;
use zora_core::startup::Item;
#[cfg(windows)]
use zora_core::{
    catalog::Scope,
    startup::{Found, with_programs},
};
use zora_helper::Session;
use zora_helper::access::FolderAccess;

use crate::run::Host;
#[cfg(windows)]
use crate::steps::Watched;

/// Tento program, ako ho spustil človek, a jeho zoznamy programov na inštaláciu a aplikácií na
/// odobratie.
#[derive(Debug)]
pub struct Program {
    #[cfg(windows)]
    pub window: zora_helper::windows::Window,
    pub list: Programs,
    pub apps: Vec<App>,
}

#[cfg(windows)]
impl Program {
    /// Kto môže meniť súbory v priečinku programu.
    pub fn folder_access(&self) -> FolderAccess {
        self.window.folder_access()
    }

    /// Prečo ZORA voľby konta nezmení.
    pub fn account_problem(&self) -> Option<&'static str> {
        self.window.account_problem()
    }

    /// Či program beží s právami správcu.
    pub fn is_elevated(&self) -> bool {
        self.window.is_elevated()
    }

    /// Pripraví beh a odovzdá ho `work`. `owner` je značka okna pre otázku UAC.
    pub fn with<T>(
        &self,
        catalog: &Catalog,
        owner: isize,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        self.prepare(catalog, owner, Found::default(), work)
    }

    /// Ako [`Self::with`], ale katalóg má aj voľby pre programy po štarte. Treba na to prečítať údaje
    /// ich súborov, preto iba tam, kde sa pracuje s voľbami.
    pub fn with_startup<T>(
        &self,
        catalog: &Catalog,
        owner: isize,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        let found = zora_win::startup::list(&[Scope::Account, Scope::Computer], true);
        self.prepare(catalog, owner, found, work)
    }

    fn prepare<T>(
        &self,
        catalog: &Catalog,
        owner: isize,
        found: Found,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        let data = zora_helper::windows::data_folder()?;
        let settings = with_programs(&catalog.settings, &found.programs);
        let mut session = self.window.session(&settings, owner);
        session.system = Box::new(Watched(zora_win::ThisComputer));
        Ok(work(session, &self.host(&settings, found, Some(data))))
    }

    /// Ako [`Self::with`], ale bez okna a bez otázok ZORY.
    pub fn unattended<T>(
        &self,
        catalog: &Catalog,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        let data = if self.is_elevated() {
            None
        } else {
            let data = zora_helper::windows::data_folder()?;
            std::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            Some(data)
        };
        // S právami správcu je konto programu iné než to prihlásené, jeho programy sa ani nečítajú.
        let scopes: &[Scope] = if self.is_elevated() {
            &[Scope::Computer]
        } else {
            &[Scope::Account, Scope::Computer]
        };
        let found = zora_win::startup::list(scopes, !self.is_elevated());
        let settings = with_programs(&catalog.settings, &found.programs);
        let mut session = self.window.unattended(&settings);
        session.system = Box::new(Watched(zora_win::ThisComputer));
        let host = Host {
            unattended: true,
            ..self.host(&settings, found, data)
        };
        Ok(work(session, &host))
    }

    /// Zapíše krátky výsledok behu s právami správcu.
    pub fn save_last_run(&self, result: &str) {
        // Keď sa zapísať nedá, ostáva návratový kód.
        let _ = self.window.save_last_run(result);
    }

    fn host<'a>(
        &'a self,
        settings: &'a [Setting],
        startup: Found,
        data: Option<std::path::PathBuf>,
    ) -> Host<'a> {
        let computer = zora_win::names::computer_name().unwrap_or_else(|_| "PC".to_owned());
        // Bez priečinka konta beží program s právami správcu a konto ani súbory programov nečíta.
        let measure = match data {
            Some(_) => zora_win::measure::measure,
            None => zora_win::measure::free_space,
        };
        Host {
            words: zora_core::describe::Words {
                catalog: settings,
                system: &Watched(zora_win::ThisComputer),
            },
            shop: zora_helper::supply::Shop {
                programs: &self.list.programs,
                inventory: &zora_helper::windows::Installed::WINDOW,
                source: &zora_helper::windows::Internet,
                today: zora_core::programs::Day::today(),
            },
            cleanup: crate::apps::Cleanup {
                apps: &self.apps,
                packages: &zora_win::packages::AccountPackages,
                problem: self.account_problem(),
            },
            startup,
            hidden: crate::log::Hidden::new(personal(&computer)),
            data,
            beside: self.window.program_folder().map(ToOwned::to_owned),
            computer,
            now: local_time(None).unwrap_or_default(),
            about: self::computer,
            meter: crate::comparison::Meter {
                now: zora_win::measure::now,
                measure,
            },
            intro: Vec::new(),
            problems: Vec::new(),
            unattended: false,
        }
    }
}

/// Zoznam programov na inštaláciu pre tento počítač.
#[cfg(windows)]
pub fn programs() -> Result<Programs, String> {
    zora_helper::windows::programs()
}

#[cfg(not(windows))]
pub fn programs() -> Result<Programs, String> {
    zora_core::programs::embedded().map_err(|_| "zoznam programov je chybný".to_owned())
}

/// Vyplní do volieb sieťový disk. Heslo dostane iba časť, ktorá ho odovzdá Windows; keď sa disk
/// nepripája, hneď sa zahodí.
pub fn with_drive(
    session: &mut Session<'_>,
    settings: &mut [Setting],
    form: Option<&Form>,
    secret: Secret,
) -> Result<(), String> {
    let drive = fill(&*session.system, settings, form, &secret)?;
    #[cfg(windows)]
    if let Some(drive) = drive {
        session.system = Box::new(Watched(zora_win::Connector::new(drive, secret)));
    }
    #[cfg(not(windows))]
    drop(drive);
    Ok(())
}

/// Prehľad počítača, zakaždým čerstvý. Trvá menej než desatinu sekundy, ale vlákno okna naň nečaká.
#[cfg(windows)]
pub fn computer() -> Computer {
    zora_win::computer::read()
}

#[cfg(not(windows))]
pub fn computer() -> Computer {
    Computer::default()
}

/// Otvorí miesto v Nastaveniach Windows, nikdy s právami správcu.
#[cfg(windows)]
pub fn open_settings(page: Page) -> Result<(), String> {
    zora_win::shell::open_settings(page).map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub fn open_settings(_: Page) -> Result<(), String> {
    Err("Nastavenia sú iba vo Windows.".to_owned())
}

/// Čo Windows hovorí o podpise programu po štarte.
#[cfg(windows)]
pub fn signature(item: &Item) -> &'static str {
    zora_win::startup::signature(item)
}

#[cfg(not(windows))]
pub fn signature(_: &Item) -> &'static str {
    "nedá sa overiť"
}

/// Požiada Windows o bežný reštart.
#[cfg(windows)]
pub fn restart() -> Result<(), String> {
    zora_win::shutdown::restart().map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub fn restart() -> Result<(), String> {
    Err("Reštartovať vie ZORA iba vo Windows.".to_owned())
}

/// Čo by v zázname prezradilo človeka alebo počítač.
#[cfg(windows)]
fn personal(computer: &str) -> Vec<(String, &'static str)> {
    let mut texts = vec![(computer.to_owned(), "<počítač>")];
    texts.extend(zora_win::process::user_name().map(|name| (name, "<konto>")));
    // …\Users\<konto>\AppData\Local\Zora; priečinok sa od mena konta môže líšiť
    let data = zora_helper::windows::data_folder().unwrap_or_default();
    let local = data.parent();
    let profile = local.and_then(|p| p.parent()).and_then(|p| p.parent());
    let path = |path: &std::path::Path| path.to_string_lossy().into_owned();
    texts.extend(local.map(|local| (path(local), "%LOCALAPPDATA%")));
    if let Some(profile) = profile {
        let name = profile.file_name();
        texts.extend(name.map(|name| (name.to_string_lossy().into_owned(), "<konto>")));
        texts.push((path(profile), "%USERPROFILE%"));
    }
    texts
}

/// Miestny čas; `None` znamená teraz, inak milisekundy od roku 1970.
#[cfg(windows)]
pub fn local_time(time: Option<u64>) -> Option<[u16; 6]> {
    let now = || {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        now.map_or(0, |now| now.as_millis() as u64)
    };
    zora_win::names::local_time(time.unwrap_or_else(now)).ok()
}

#[cfg(not(windows))]
impl Program {
    pub fn folder_access(&self) -> FolderAccess {
        FolderAccess::ThisAccount
    }

    pub fn account_problem(&self) -> Option<&'static str> {
        None
    }

    pub fn is_elevated(&self) -> bool {
        false
    }

    pub fn with<T>(
        &self,
        _: &Catalog,
        _: isize,
        _: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        Err("Počítač vie ZORA zisťovať a meniť iba vo Windows.".to_owned())
    }

    pub fn with_startup<T>(
        &self,
        catalog: &Catalog,
        owner: isize,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        self.with(catalog, owner, work)
    }

    pub fn unattended<T>(
        &self,
        catalog: &Catalog,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        self.with(catalog, 0, work)
    }

    pub fn save_last_run(&self, _: &str) {}
}

#[cfg(not(windows))]
pub fn local_time(_: Option<u64>) -> Option<[u16; 6]> {
    None
}
