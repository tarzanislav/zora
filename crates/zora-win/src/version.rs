//! Edícia a zostava Windows a procesor počítača.

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_ARM64;
use windows_sys::Win32::System::SystemInformation::{
    GetProductInfo, OSVERSIONINFOW, PRODUCT_CORE, PRODUCT_CORE_COUNTRYSPECIFIC, PRODUCT_CORE_N,
    PRODUCT_CORE_SINGLELANGUAGE, PRODUCT_EDUCATION, PRODUCT_EDUCATION_N, PRODUCT_ENTERPRISE,
    PRODUCT_ENTERPRISE_EVALUATION, PRODUCT_ENTERPRISE_N, PRODUCT_ENTERPRISE_N_EVALUATION,
    PRODUCT_ENTERPRISE_S, PRODUCT_ENTERPRISE_S_EVALUATION, PRODUCT_ENTERPRISE_S_N,
    PRODUCT_ENTERPRISE_S_N_EVALUATION, PRODUCT_PRO_WORKSTATION, PRODUCT_PRO_WORKSTATION_N,
    PRODUCT_PROFESSIONAL, PRODUCT_PROFESSIONAL_N,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
use zora_core::catalog::Edition;
use zora_core::programs::Processor;
use zora_core::system::{SystemError, Windows};

use crate::error::check_bool;

/// Pro Education a jej verzia N; knižnica tieto dve čísla nemá.
const PRODUCT_PRO_FOR_EDUCATION: u32 = 0xA4;
const PRODUCT_PRO_FOR_EDUCATION_N: u32 = 0xA5;

/// Skutočný procesor počítača. Program pre x64 beží aj na ARM a tam ho Windows inak zatají.
pub fn processor() -> Result<Processor, SystemError> {
    let (mut program, mut computer) = (0, 0);
    // SAFETY: volanie nemá podmienky, vráti stálu značku tohto programu.
    let own = unsafe { GetCurrentProcess() };
    // SAFETY: značka programu platí, `program` a `computer` sú miesta na výsledok.
    check_bool(unsafe { IsWow64Process2(own, &mut program, &mut computer) })?;
    Ok(if computer == IMAGE_FILE_MACHINE_ARM64 {
        Processor::Arm64
    } else {
        Processor::X64
    })
}

pub(crate) fn read() -> Result<Windows, SystemError> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // Na rozdiel od GetVersionEx hovorí pravdu bez ohľadu na manifest programu.
    // SAFETY: `version` má vyplnenú vlastnú dĺžku a je miestom na výsledok.
    if unsafe { RtlGetVersion(&mut version) } < 0 {
        return Err(SystemError::Other(
            "Windows neprezradil svoju verziu".to_owned(),
        ));
    }
    let mut product = 0;
    // SAFETY: `product` je miesto na výsledok; ostatné sú iba čísla.
    check_bool(unsafe {
        GetProductInfo(
            version.dwMajorVersion,
            version.dwMinorVersion,
            0,
            0,
            &mut product,
        )
    })?;
    Ok(Windows {
        edition: edition(product),
        build: version.dwBuildNumber,
    })
}

/// Verzie N, jednojazyčné, skúšobné a LTSC sa líšia výbavou, nie spôsobom nastavenia, preto patria
/// k základnej edícii. Windows Server a iné druhy katalóg nepozná.
fn edition(product: u32) -> Option<Edition> {
    match product {
        PRODUCT_CORE
        | PRODUCT_CORE_N
        | PRODUCT_CORE_SINGLELANGUAGE
        | PRODUCT_CORE_COUNTRYSPECIFIC => Some(Edition::Home),
        PRODUCT_PROFESSIONAL
        | PRODUCT_PROFESSIONAL_N
        | PRODUCT_PRO_WORKSTATION
        | PRODUCT_PRO_WORKSTATION_N => Some(Edition::Pro),
        PRODUCT_PRO_FOR_EDUCATION | PRODUCT_PRO_FOR_EDUCATION_N => Some(Edition::ProEducation),
        PRODUCT_EDUCATION | PRODUCT_EDUCATION_N => Some(Edition::Education),
        PRODUCT_ENTERPRISE
        | PRODUCT_ENTERPRISE_N
        | PRODUCT_ENTERPRISE_EVALUATION
        | PRODUCT_ENTERPRISE_N_EVALUATION
        | PRODUCT_ENTERPRISE_S
        | PRODUCT_ENTERPRISE_S_N
        | PRODUCT_ENTERPRISE_S_EVALUATION
        | PRODUCT_ENTERPRISE_S_N_EVALUATION => Some(Edition::Enterprise),
        _ => None,
    }
}
