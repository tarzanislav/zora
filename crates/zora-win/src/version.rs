//! Edícia a zostava Windows.

use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::System::SystemInformation::{
    GetProductInfo, OSVERSIONINFOW, PRODUCT_CORE, PRODUCT_CORE_COUNTRYSPECIFIC, PRODUCT_CORE_N,
    PRODUCT_CORE_SINGLELANGUAGE, PRODUCT_EDUCATION, PRODUCT_EDUCATION_N, PRODUCT_ENTERPRISE,
    PRODUCT_ENTERPRISE_EVALUATION, PRODUCT_ENTERPRISE_N, PRODUCT_ENTERPRISE_N_EVALUATION,
    PRODUCT_ENTERPRISE_S, PRODUCT_ENTERPRISE_S_EVALUATION, PRODUCT_ENTERPRISE_S_N,
    PRODUCT_ENTERPRISE_S_N_EVALUATION, PRODUCT_PRO_WORKSTATION, PRODUCT_PRO_WORKSTATION_N,
    PRODUCT_PROFESSIONAL, PRODUCT_PROFESSIONAL_N,
};
use zora_core::catalog::Edition;
use zora_core::system::{SystemError, Windows};

use crate::error::check_bool;

/// Pro Education a jej verzia N; knižnica tieto dve čísla nemá.
const PRODUCT_PRO_FOR_EDUCATION: u32 = 0xA4;
const PRODUCT_PRO_FOR_EDUCATION_N: u32 = 0xA5;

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
