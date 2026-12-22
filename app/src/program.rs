//! Spojenie okna s počítačom. Mimo Windows sa okno dá preložiť, ale nič nevie zistiť ani zmeniť.

use zora_core::catalog::{Catalog, Setting};
use zora_core::drive::{Form, fill};
use zora_core::secret::Secret;
use zora_helper::Session;
use zora_helper::access::FolderAccess;

use crate::run::Host;

/// Tento program, ako ho spustil človek.
#[derive(Debug)]
pub struct Program(#[cfg(windows)] pub zora_helper::windows::Window);

#[cfg(windows)]
impl Program {
    /// Kto môže meniť súbory v priečinku programu.
    pub fn folder_access(&self) -> FolderAccess {
        self.0.folder_access()
    }

    /// Prečo ZORA voľby konta nezmení.
    pub fn account_problem(&self) -> Option<&'static str> {
        self.0.account_problem()
    }

    /// Pripraví beh a odovzdá ho `work`. `owner` je značka okna pre otázku UAC.
    pub fn with<T>(
        &self,
        catalog: &Catalog,
        owner: isize,
        work: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        use zora_win::names::computer_name;

        use crate::log::Hidden;

        let system = zora_win::ThisComputer;
        let data = zora_helper::windows::data_folder()?;
        let computer = computer_name().unwrap_or_else(|_| "PC".to_owned());
        let host = Host {
            words: zora_core::describe::Words {
                catalog: &catalog.settings,
                system: &system,
            },
            hidden: Hidden::new(personal(&data, &computer)),
            data,
            beside: self.0.program_folder().map(ToOwned::to_owned),
            computer,
            now: local_time(None).unwrap_or_default(),
        };
        Ok(work(self.0.session(&catalog.settings, owner), &host))
    }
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
        session.system = Box::new(zora_win::Connector::new(drive, secret));
    }
    #[cfg(not(windows))]
    drop(drive);
    Ok(())
}

/// Čo by v zázname prezradilo človeka alebo počítač.
#[cfg(windows)]
fn personal(data: &std::path::Path, computer: &str) -> Vec<(String, &'static str)> {
    let mut texts = vec![(computer.to_owned(), "<počítač>")];
    texts.extend(zora_win::process::user_name().map(|name| (name, "<konto>")));
    // …\Users\<konto>\AppData\Local\Zora; priečinok sa od mena konta môže líšiť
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

    pub fn with<T>(
        &self,
        _: &Catalog,
        _: isize,
        _: impl FnOnce(Session<'_>, &Host<'_>) -> T,
    ) -> Result<T, String> {
        Err("Počítač vie ZORA zisťovať a meniť iba vo Windows.".to_owned())
    }
}

#[cfg(not(windows))]
pub fn local_time(_: Option<u64>) -> Option<[u16; 6]> {
    None
}
