//! Spustenie inštalátora s právami správcu: vlastné krátke prostredie, oddelená plocha a úloha, po
//! ktorej nič neostane bežať.

use std::ffi::OsString;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GENERIC_ALL, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Environment::SetEnvironmentStringsW;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows_sys::Win32::System::Registry::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE};
use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, HDESK};
use windows_sys::Win32::System::Threading::{
    CREATE_DEFAULT_ERROR_MODE, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX86,
    FOLDERID_Public,
};
use zora_core::catalog::Hive;
use zora_core::system::SystemError;

use crate::error::{check_bool, error, last_code, wide};
use crate::process::system_folder;
use crate::registry::Key;
use crate::security::{Descriptor, known_folder, random_key, wide_path};
use crate::vault::{program_files, program_files_32};

/// Na oddelenú plochu sa dostanú iba správcovia a systém.
const DESKTOP: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)";

/// Oddelená plocha. Človek pri počítači ani programy jeho konta okná inštalátora nevidia, takže cez ne
/// nespustia nič s právami správcu.
struct Desktop {
    handle: HDESK,
    name: Vec<u16>,
}

impl Desktop {
    fn create() -> Result<Self, SystemError> {
        let mut name = wide(&format!("Zora-{}", random_key()?))?;
        let descriptor = Descriptor::new(DESKTOP)?;
        let attributes = descriptor.attributes();
        // SAFETY: `name` je ukončený nulou, `attributes` aj `descriptor` volanie prežijú; obrazovka
        // a jej režim majú byť nulové.
        let handle = unsafe {
            CreateDesktopW(
                name.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                GENERIC_ALL,
                &attributes,
            )
        };
        if handle.is_null() {
            return Err(error(last_code()));
        }
        Ok(Self { handle, name })
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: plochu založil `create`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { CloseDesktop(self.handle) };
    }
}

/// Úloha, do ktorej patrí spustený program a všetko, čo spustí on. Odísť z nej nemôžu.
struct Job(OwnedHandle);

impl Job {
    fn create() -> Result<Self, SystemError> {
        // SAFETY: nulové ukazovatele znamenajú predvolené zabezpečenie a úlohu bez názvu.
        let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if job.is_null() {
            return Err(error(last_code()));
        }
        // SAFETY: úloha je práve založená, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(job) }))
    }

    /// Koľko programov v nej ešte beží.
    fn active(&self) -> Result<u32, SystemError> {
        let mut state = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: úloha je otvorená, `state` je miesto na výsledok a jeho dĺžka je skutočná.
        check_bool(unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut state).cast(),
                size_of_val(&state) as u32,
                ptr::null_mut(),
            )
        })?;
        Ok(state.ActiveProcesses)
    }

    /// Počká do `end`, kým všetko skončí. Vráti, či sa dočkal.
    fn is_finished(&self, end: Instant) -> Result<bool, SystemError> {
        while self.active()? > 0 {
            if Instant::now() >= end {
                return Ok(false);
            }
            sleep(Duration::from_millis(100));
        }
        Ok(true)
    }
}

/// Spustí `program` s celým príkazovým riadkom `line` v chránenom priečinku `folder` a počká, kým
/// skončí. Vráti jeho kód, alebo `None`, keď ani po `limit` neskončil; násilím sa neukončuje.
///
/// Programy, ktoré po ňom ostali, dostanú ešte `rest` a potom sa ukončia. Bez `rest` sa na ne čaká
/// rovnako ako na hlavný program: niektoré odinštalátory prácu odovzdajú vlastnej kópii a skončia.
pub fn run(
    program: &Path,
    line: &str,
    folder: &Path,
    limit: Duration,
    rest: Option<Duration>,
) -> Result<Option<u32>, SystemError> {
    let end = Instant::now() + limit;
    let mut desktop = Desktop::create()?;
    let job = Job::create()?;
    let program = wide_path(program.as_os_str())?;
    let mut line = wide(line)?;
    let environment = environment(folder)?;
    let folder = wide_path(folder.as_os_str())?;
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop.name.as_mut_ptr(),
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // Program sa pohne, až keď je v úlohe.
    let flags = CREATE_SUSPENDED
        | CREATE_UNICODE_ENVIRONMENT
        | CREATE_NO_WINDOW
        | CREATE_DEFAULT_ERROR_MODE;
    // SAFETY: všetky texty sú ukončené nulou, prostredie dvoma, `line` je zapisovateľný a všetko
    // volanie prežije. Nulové zabezpečenie je predvolené a nič sa nededí.
    check_bool(unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            flags,
            environment.as_ptr().cast(),
            folder.as_ptr(),
            &start,
            &mut started,
        )
    })?;
    // SAFETY: proces je práve spustený, patrí iba tejto hodnote a zatvára sa cez CloseHandle.
    let process = unsafe { OwnedHandle::from_raw_handle(started.hProcess) };
    // SAFETY: to isté platí o jeho prvom vlákne.
    let thread = unsafe { OwnedHandle::from_raw_handle(started.hThread) };
    // SAFETY: úloha aj proces sú otvorené.
    let assigned =
        unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), process.as_raw_handle()) };
    if let Err(error) = check_bool(assigned) {
        // SAFETY: proces je otvorený a ešte nič neurobil.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        return Err(error);
    }
    // SAFETY: vlákno je otvorené a čaká na spustenie.
    unsafe { ResumeThread(thread.as_raw_handle()) };
    let wait = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: proces je otvorený.
    match unsafe { WaitForSingleObject(process.as_raw_handle(), wait) } {
        WAIT_OBJECT_0 => {}
        WAIT_TIMEOUT => return Ok(None),
        _ => return Err(error(last_code())),
    }
    let mut code = 0;
    // SAFETY: proces je otvorený a `code` je miesto na výsledok.
    check_bool(unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) })?;
    match rest {
        None if !job.is_finished(end)? => return Ok(None),
        Some(rest) if !job.is_finished(Instant::now() + rest)? => {
            // SAFETY: úloha je otvorená.
            check_bool(unsafe { TerminateJobObject(job.0.as_raw_handle(), 1) })?;
        }
        _ => {}
    }
    Ok(Some(code))
}

/// Nahradí premenné prostredia tohto programu tými, čo dostáva inštalátor. Volá to skrytá časť hneď na
/// začiatku: Windows jej dá premenné konta, a z tých by si knižnice Windows mohli zložiť cestu, ktorú
/// určil niekto iný. Dočasné súbory nepoužíva; keby predsa, smerujú tam, kam bežné konto nezapíše.
pub fn replace_environment() -> Result<(), SystemError> {
    let set = |block: &[u16]| {
        // SAFETY: blok sa končí dvoma nulami a volanie prežije. Volá sa na začiatku programu, kým iné
        // vlákno premenné nečíta.
        check_bool(unsafe { SetEnvironmentStringsW(block.as_ptr()) })
    };
    let system = system_folder()?;
    // Niektoré priečinky Windows skladá z premenných, preto najprv iba tie, ktoré od nich nezávisia.
    set(&block(&system_variables(&system))?)?;
    set(&environment(&system)?)
}

/// Premenné, ktoré určuje Windows pre celý počítač. V konte nemajú čo robiť. `Path`, `TEMP` a `TMP` tu
/// nie sú: tie má vlastné každé konto a balíku MSI cestu nezmenia.
const COMPUTER_VARIABLES: [&str; 13] = [
    "ALLUSERSPROFILE",
    "CommonProgramFiles",
    "CommonProgramFiles(x86)",
    "CommonProgramW6432",
    "ComSpec",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "PUBLIC",
    "SystemDrive",
    "SystemRoot",
    "windir",
];

/// Ktoré z premenných počítača má konto prepísané v registri. Číta ich odtiaľ služba Windows Installer,
/// naše prostredie k nej neprejde.
pub fn overridden_variables() -> Result<Vec<String>, SystemError> {
    /// Dočasné premenné; pre každé prihlásenie majú ešte vlastný podkľúč.
    const VOLATILE: &str = "Volatile Environment";
    let mut found = Vec::new();
    let mut keys = vec!["Environment".to_owned(), VOLATILE.to_owned()];
    if let Some(key) = Key::open(Hive::CurrentUser, VOLATILE, KEY_ENUMERATE_SUB_KEYS)? {
        let names = key.names()?.into_iter();
        keys.extend(names.map(|name| format!(r"{VOLATILE}\{name}")));
    }
    for key in keys {
        if let Some(key) = Key::open(Hive::CurrentUser, &key, KEY_QUERY_VALUE)? {
            let names = key.value_names()?.into_iter();
            found.extend(names.filter(|name| {
                let mut all = COMPUTER_VARIABLES.iter();
                all.any(|own| own.eq_ignore_ascii_case(name))
            }));
        }
    }
    Ok(found)
}

/// Kým skrytá časť inštaluje, počítač sám nezaspí; obrazovka zhasnúť smie. Skončí sa to s jej vláknom.
pub fn keep_awake() {
    // SAFETY: volanie nemá podmienky, platí iba pre toto vlákno.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
}

/// Kde je Windows, podľa jeho systémového priečinka.
fn system_variables(system: &Path) -> [(&'static str, OsString); 3] {
    let windows = system.parent().unwrap_or(system);
    let drive: String = windows.to_string_lossy().chars().take(2).collect();
    [
        ("SystemDrive", drive.into()),
        ("SystemRoot", windows.into()),
        ("windir", windows.into()),
    ]
}

/// Celé prostredie skrytej časti a inštalátora. Zo súčasného neberie nič: to mohlo určiť konto.
/// Dočasné súbory aj profil konta smerujú do `folder`. Pri inštalátore je to chránený priečinok, takže
/// nepracuje so súbormi, ktoré by mu niekto nastražil.
fn environment(folder: &Path) -> Result<Vec<u16>, SystemError> {
    let system = system_folder()?;
    let [drive, windows, windir] = system_variables(&system);
    let programs = program_files()?;
    let common = known_folder(&FOLDERID_ProgramFilesCommon)?;
    let shared = known_folder(&FOLDERID_ProgramData)?;
    let mut path = system.clone().into_os_string();
    for more in [&windows.1, system.join("Wbem").as_os_str()] {
        path.push(";");
        path.push(more);
    }
    let architecture = if cfg!(target_arch = "aarch64") {
        "ARM64"
    } else {
        "AMD64"
    };
    let vault = || folder.as_os_str().to_owned();
    // Windows chce premenné zoradené podľa názvu.
    let variables: [(&str, OsString); 23] = [
        ("ALLUSERSPROFILE", shared.clone().into()),
        ("APPDATA", vault()),
        ("CommonProgramFiles", common.clone().into()),
        (
            "CommonProgramFiles(x86)",
            known_folder(&FOLDERID_ProgramFilesCommonX86)?.into(),
        ),
        ("CommonProgramW6432", common.into()),
        ("ComSpec", system.join("cmd.exe").into()),
        ("LOCALAPPDATA", vault()),
        ("OS", "Windows_NT".into()),
        ("Path", path),
        ("PATHEXT", ".COM;.EXE;.BAT;.CMD".into()),
        ("PROCESSOR_ARCHITECTURE", architecture.into()),
        ("ProgramData", shared.into()),
        ("ProgramFiles", programs.clone().into()),
        ("ProgramFiles(x86)", program_files_32()?.into()),
        ("ProgramW6432", programs.into()),
        (
            "PSModulePath",
            system.join(r"WindowsPowerShell\v1.0\Modules").into(),
        ),
        ("PUBLIC", known_folder(&FOLDERID_Public)?.into()),
        drive,
        windows,
        ("TEMP", vault()),
        ("TMP", vault()),
        ("USERPROFILE", vault()),
        windir,
    ];
    block(&variables)
}

/// Premenné tak, ako ich chce Windows: každá sa končí nulou a za poslednou je ešte jedna.
fn block(variables: &[(&str, OsString)]) -> Result<Vec<u16>, SystemError> {
    let mut block = Vec::new();
    for (name, value) in variables {
        let mut variable = OsString::from(name);
        variable.push("=");
        variable.push(value);
        block.extend(wide_path(&variable)?);
    }
    block.push(0);
    Ok(block)
}
