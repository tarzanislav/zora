//! Prehľad počítača. Iba číta a nepotrebuje práva správcu; čo sa zistiť nedá, je `None`.

use std::os::windows::io::AsRawHandle;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DRP_DEVICEDESC, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_Registry_PropertyW,
    CM_Get_DevNode_Status, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS, DN_HAS_PROBLEM,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY,
    StorageDeviceSeekPenaltyProperty,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx,
    MEMORYSTATUSEX, RelationProcessorCore,
};
use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::computer::{Computer, Device, count_records, is_fault, name};
use zora_core::system::SystemError;

use crate::registry::{self, Key};
use crate::{files, power, version, volume};

const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const BIOS: &str = r"HARDWARE\DESCRIPTION\System\BIOS";
const PROCESSOR: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
const NAMES: &str = r"SYSTEM\CurrentControlSet\Control\ComputerName";
/// Kľúče, ktoré Windows založí, keď aktualizácia alebo súčasť čaká na reštart.
const WAITING: [&str; 2] = [
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
];

/// Zistí všetko naraz.
pub fn read() -> Computer {
    let revision = registry::read(Hive::LocalMachine, VERSION, "UBR");
    Computer {
        windows: version::read().ok(),
        release: text(VERSION, "DisplayVersion"),
        revision: match revision {
            Ok(Some(RegistryData::Dword(number))) => Some(number),
            _ => None,
        },
        maker: text(BIOS, "SystemManufacturer"),
        model: text(BIOS, "SystemProductName"),
        portable: power::is_portable(),
        battery: power::battery(),
        processor: text(PROCESSOR, "ProcessorNameString"),
        cores: cores(),
        threads: threads(),
        memory: installed_memory().or_else(usable_memory),
        solid: is_solid(),
        disk: disk(),
        modern_standby: power::has_modern_standby(),
        devices: devices(),
        restart: waits_for_restart(),
    }
}

fn text(key: &str, value: &str) -> Option<String> {
    match registry::read(Hive::LocalMachine, key, value) {
        Ok(Some(RegistryData::String(text))) => name(&text),
        _ => None,
    }
}

fn cores() -> Option<u32> {
    let mut size = 0;
    // SAFETY: bez miesta na výsledok funkcia iba zapíše potrebnú dĺžku do `size`.
    unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, ptr::null_mut(), &mut size) };
    // Po ôsmich bajtoch, aby bolo miesto zarovnané pre štruktúru Windows.
    let mut records = vec![0_u64; size.div_ceil(8) as usize];
    // SAFETY: `records` je zarovnané miesto na výsledok, dlhé aspoň `size` bajtov.
    let done = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            records.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let bytes: Vec<u8> = records.into_iter().flat_map(u64::to_le_bytes).collect();
    (done != 0)
        .then(|| count_records(bytes.get(..size as usize)?))
        .flatten()
}

fn threads() -> Option<u32> {
    // SAFETY: volanie nemá podmienky, číslo znamená všetky skupiny procesorov.
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    (count > 0).then_some(count)
}

/// Pamäť, ktorá je v počítači osadená. Virtuálny počítač ju Windows povedať nemusí.
fn installed_memory() -> Option<u64> {
    let mut kilobytes = 0;
    // SAFETY: `kilobytes` je miesto na výsledok.
    let done = unsafe { GetPhysicallyInstalledSystemMemory(&mut kilobytes) };
    (done != 0 && kilobytes > 0)
        .then(|| kilobytes.checked_mul(1024))
        .flatten()
}

/// Pamäť, ktorú vidí Windows, teda bez časti pre firmvér a grafiku.
fn usable_memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` má vyplnenú vlastnú dĺžku a je miestom na výsledok.
    let done = unsafe { GlobalMemoryStatusEx(&mut status) };
    (done != 0).then_some(status.ullTotalPhys)
}

fn disk() -> Option<(u64, u64)> {
    let root = volume::root().ok()?;
    let (mut size, mut free) = (0, 0);
    // SAFETY: `root` je ukončený nulou, `size` a `free` sú miesta na výsledok; miesto pre toto konto
    // netreba, ten ukazovateľ smie byť nulový.
    let done = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), ptr::null_mut(), &mut size, &mut free) };
    (done != 0).then_some((size, free))
}

/// Či disk s Windows nemá hlavičku, ktorá sa musí presúvať, teda je to SSD.
fn is_solid() -> Option<bool> {
    let [letter, ..] = volume::root().ok()?;
    let letter = char::from_u32(letter.into())?;
    let volume = files::open_volume(letter).ok()?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    // DEVICE_SEEK_PENALTY_DESCRIPTOR: verzia, dĺžka a jeden bajt áno alebo nie.
    let mut answer = [0_u32; 3];
    let mut size = 0;
    // SAFETY: disk je otvorený, `query` a `answer` majú uvedenú skutočnú dĺžku, `size` je miesto na
    // výsledok a volanie sa nerobí na pozadí, preto smie byť posledný ukazovateľ nulový.
    let done = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of_val(&query) as u32,
            (&raw mut answer).cast(),
            size_of_val(&answer) as u32,
            &mut size,
            ptr::null_mut(),
        )
    };
    let [.., moves] = answer;
    (done != 0 && size > 8).then_some(moves & 0xff == 0)
}

/// Pripojené zariadenia, ktoré hlásia chybu.
fn devices() -> Option<Vec<Device>> {
    let mut size = 0;
    // SAFETY: `size` je miesto na výsledok; bez filtra podľa názvu smie byť ukazovateľ nulový.
    let code =
        unsafe { CM_Get_Device_ID_List_SizeW(&mut size, ptr::null(), CM_GETIDLIST_FILTER_PRESENT) };
    if code != CR_SUCCESS {
        return None;
    }
    // Medzi dvoma volaniami môže zariadenie pribudnúť.
    let mut ids = vec![0; size as usize + 1024];
    // SAFETY: `ids` je miesto na výsledok a jeho dĺžka je skutočná; filter ako vyššie.
    let code = unsafe {
        CM_Get_Device_ID_ListW(
            ptr::null(),
            ids.as_mut_ptr(),
            ids.len() as u32,
            CM_GETIDLIST_FILTER_PRESENT,
        )
    };
    // Každé označenie sa končí nulou a zoznam prázdnym označením.
    let ids = ids.split_inclusive(|unit| *unit == 0);
    let ids = ids.take_while(|id| id.len() > 1 && id.ends_with(&[0]));
    (code == CR_SUCCESS).then(|| ids.filter_map(faulty).collect())
}

/// Zariadenie s týmto označením (ukončeným nulou), ak hlási chybu.
fn faulty(id: &[u16]) -> Option<Device> {
    let mut device = 0;
    // SAFETY: `id` je ukončené nulou a `device` je miesto na výsledok.
    let code = unsafe { CM_Locate_DevNodeW(&mut device, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    let (mut status, mut problem) = (0, 0);
    // SAFETY: `status` a `problem` sú miesta na výsledok; neplatné zariadenie funkcia odmietne.
    let known = code == CR_SUCCESS
        && unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, device, 0) } == CR_SUCCESS;
    let faulty = known && status & DN_HAS_PROBLEM != 0 && is_fault(problem);
    faulty.then(|| Device {
        name: description(device),
        problem,
    })
}

/// Názov z ovládača. Názov, ktorý zariadeniu dal človek, sa nečíta, býva v ňom meno.
fn description(device: u32) -> Option<String> {
    let mut text = [0_u16; 256];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: `text` je miesto na výsledok a `size` jeho skutočná dĺžka v bajtoch; druh údaja
    // netreba, ten ukazovateľ smie byť nulový.
    let code = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            device,
            CM_DRP_DEVICEDESC,
            ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    let text = text.split(|unit| *unit == 0).next()?;
    (code == CR_SUCCESS)
        .then(|| name(&String::from_utf16_lossy(text)))
        .flatten()
}

/// Čaká aktualizácia, súčasť Windows alebo nový názov počítača.
fn waits_for_restart() -> Option<bool> {
    let exists = |key| match Key::exists(Hive::LocalMachine, key) {
        // Zamknutý kľúč existuje.
        Err(SystemError::Denied) => Some(true),
        result => result.ok(),
    };
    let known: Vec<bool> = WAITING.into_iter().filter_map(exists).collect();
    let set = text(&format!(r"{NAMES}\ComputerName"), "ComputerName");
    let active = text(&format!(r"{NAMES}\ActiveComputerName"), "ComputerName");
    let renamed = set.is_some() && active.is_some() && set != active;
    if renamed || known.contains(&true) {
        Some(true)
    } else {
        (known.len() == WAITING.len()).then_some(false)
    }
}
