//! Kontrola súboru programu, ktorý namiesto odtlačku má pravidlá: na skutočnom súbore vykoná presne to, čo
//! skrytá časť, a povie, kto ho podpísal. Zmena podpisovateľa sa tak ukáže tu, nie až človeku v okne.

use std::path::Path;

use crate::Outcome;

/// Overí súbor `path` programu pre tento počítač, alebo pre iný procesor (`x64`, `arm64`).
#[cfg(windows)]
pub fn check(path: &Path, processor: Option<&str>) -> Result<Outcome, String> {
    use zora_core::programs::{Authority, Evidence, Processor, embedded};
    use zora_win::files::lock_file;
    use zora_win::package::SignedPackage;

    let processor = match processor {
        None => zora_win::version::processor().map_err(|error| error.to_string())?,
        Some("x64") => Processor::X64,
        Some("arm64") => Processor::Arm64,
        Some(_) => return Err("procesor je x64 alebo arm64".to_owned()),
    };
    let list = embedded().map_err(|_| "zoznam programov je chybný")?;
    let mut programs = list.on(processor).programs.into_iter();
    let program = programs
        .find(|program| program.latest.is_some())
        .ok_or("v zozname nie je program s pravidlami namiesto odtlačku")?;
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    let file = lock_file(&path).map_err(|error| error.to_string())?;
    let package = SignedPackage::new(&file, &path);
    let mut findings = Vec::new();
    if package.is_revoked() {
        findings.push("certifikát podpisu je odvolaný".to_owned());
    }
    let signer = package.signature().map_or_else(
        |reason| reason,
        |found| {
            let chain = |chain: Vec<Authority>| {
                let one = |one: Authority| format!("{} (kľúč {})", one.name, one.key);
                let chain: Vec<_> = chain.into_iter().map(one).collect();
                chain.join(" ← ")
            };
            format!(
                "podpísal {} ({}) ← {}; časová pečiatka ← {}",
                found.name,
                found.organization,
                chain(found.issuers),
                chain(found.stamp_issuers)
            )
        },
    );
    let version = match program.verify(&package) {
        Ok(exact) => exact.version,
        Err(reason) => {
            findings.push(format!("{}: {reason}", program.id));
            "neoverená".to_owned()
        }
    };
    let size = package.size()?;
    Ok(Outcome {
        findings: (findings.into_iter())
            .map(crate::report::Finding::general)
            .collect(),
        summary: format!("{size} bajtov, verzia {version}, {signer}"),
    })
}

/// Podpis balíka overuje Windows.
#[cfg(not(windows))]
pub fn check(_: &Path, _: Option<&str>) -> Result<Outcome, String> {
    Err("podpis balíka sa dá overiť iba vo Windows".to_owned())
}
