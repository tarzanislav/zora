//! Naplánované úlohy, ktoré konto smie vidieť. Plánovač úloh má iba rozhranie COM.

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_ENUM_HIDDEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;
use zora_core::system::SystemError;

use crate::wmi::{apart, done};

/// Najviac toľko úloh sa prečíta. Bežný počítač ich má okolo dvesto.
const MAX_TASKS: usize = 2000;

/// Jedna úloha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Priečinok a názov, napríklad `\Priečinok\Úloha`.
    pub path: String,
    /// Či je zapnutá.
    pub on: bool,
}

/// Všetky úlohy, aj skryté. Priečinok ani úloha, ktoré sa prečítať nedajú, v zozname nie sú.
pub fn list() -> Result<Vec<Task>, SystemError> {
    apart(|| {
        // SAFETY: označenie je stále a COM v tomto vlákne beží.
        let service: windows::core::Result<ITaskService> =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) };
        let service = done(service)?;
        let own = VARIANT::default();
        // SAFETY: prázdne údaje znamenajú tento počítač a konto, pod ktorým program beží.
        done(unsafe { service.Connect(&own, &own, &own, &own) })?;
        // SAFETY: text volanie prežije.
        let root = done(unsafe { service.GetFolder(&BSTR::from(r"\")) })?;
        let mut waiting = vec![root];
        let mut all = Vec::new();
        while let Some(folder) = waiting.pop() {
            all.extend(inside(&folder));
            waiting.extend(folders(&folder));
            if all.len() >= MAX_TASKS {
                break;
            }
        }
        all.truncate(MAX_TASKS);
        Ok(all)
    })
}

fn inside(folder: &ITaskFolder) -> Vec<Task> {
    // SAFETY: priečinok je platný.
    let Ok(tasks) = (unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) }) else {
        return Vec::new();
    };
    // SAFETY: zoznam je platný.
    let count = unsafe { tasks.Count() }.unwrap_or(0);
    let read = |index: i32| {
        // SAFETY: zoznam je platný a neplatné poradie odmietne.
        let task = unsafe { tasks.get_Item(&VARIANT::from(index)) }.ok()?;
        // SAFETY: úloha je platná.
        let path = unsafe { task.Path() }.ok()?.to_string();
        // SAFETY: ako vyššie.
        let on = unsafe { task.Enabled() }.ok()?.as_bool();
        Some(Task { path, on })
    };
    // Počíta sa od jednotky.
    (1..=count).filter_map(read).collect()
}

fn folders(folder: &ITaskFolder) -> Vec<ITaskFolder> {
    // SAFETY: priečinok je platný; nula je jediná prípustná voľba.
    let Ok(folders) = (unsafe { folder.GetFolders(0) }) else {
        return Vec::new();
    };
    // SAFETY: zoznam je platný.
    let count = unsafe { folders.Count() }.unwrap_or(0);
    // SAFETY: ako pri úlohách.
    let read = |index: i32| unsafe { folders.get_Item(&VARIANT::from(index)) }.ok();
    (1..=count).filter_map(read).collect()
}
