//! Kontrola ochrán hotového súboru `Zora.exe`, vlastným čítaním formátu PE.
//!
//! Nastavenia prekladača sa dajú ľahko stratiť (stačí premenná `RUSTFLAGS`), preto sa overuje
//! výsledok, nie nastavenie. Polia opisuje dokument Microsoftu „PE Format“
//! (<https://learn.microsoft.com/en-us/windows/win32/debug/pe-format>).

use std::fs;
use std::path::Path;

use crate::Outcome;
use crate::report::{Finding, notice};

const MACHINE_X64: u16 = 0x8664;
const MAGIC_PE32_PLUS: u16 = 0x020b;
const SUBSYSTEM_GUI: u16 = 2;
const RELOCATIONS_STRIPPED: u16 = 0x0001;
/// Hľadať knižnice iba v System32 (`LOAD_LIBRARY_SEARCH_SYSTEM32`).
const SEARCH_SYSTEM32: u16 = 0x0800;

/// Vlastnosti v `DllCharacteristics` a ich význam.
const CHARACTERISTICS: &[(u16, &str)] = &[
    (0x0040, "ASLR (DYNAMICBASE)"),
    (0x0020, "ASLR v 64-bitovom priestore (HIGHENTROPYVA)"),
    (0x0100, "DEP (NXCOMPAT)"),
    (0x4000, "Control Flow Guard (GUARD_CF)"),
];
/// Knižnice, ktoré smie Windows načítať už pri štarte: sú na jeho zozname KnownDLLs, takže sa vždy
/// berú zo systému aj so svojimi vlastnými. Každá iná by si svoje knižnice hľadala aj vedľa
/// programu, preto patrí medzi oneskorené (`.cargo/config.toml`). Aj `comctl32`: vyberá ju manifest
/// a dá sa podvrhnúť priečinkom „<program>.local“.
const SAFE_AT_START: &[&str] = &[
    "advapi32.dll",
    "bcryptprimitives.dll",
    "combase.dll",
    "gdi32.dll",
    "imm32.dll",
    "kernel32.dll",
    "msvcrt.dll",
    "ntdll.dll",
    "ole32.dll",
    "oleaut32.dll",
    "shell32.dll",
    "shlwapi.dll",
    "user32.dll",
];
/// Názvy, ktoré Windows prekladá na svoje knižnice sám, bez hľadania súboru.
const API_SET: &str = "api-ms-win-";

/// Program je pre CFG preložený a má tabuľku povolených cieľov.
const GUARD_INSTRUMENTED: u32 = 0x0100;
const GUARD_TABLE: u32 = 0x0400;

const DIRECTORY_IMPORT: usize = 1;
const DIRECTORY_LOAD_CONFIG: usize = 10;
const DIRECTORY_DELAY_IMPORT: usize = 13;

/// Overí súbor na zadanej ceste.
pub fn check(path: &Path) -> Result<Outcome, String> {
    let bytes = fs::read(path).map_err(|e| format!("súbor sa nedá prečítať: {e}"))?;
    let image = Image::read(&bytes)?;
    notice(&format!(
        "verify-exe: knižnice pri štarte: {}; pri prvom použití: {}",
        image.at_start.join(", "),
        image.delayed.join(", ")
    ));
    Ok(Outcome {
        findings: image.problems().into_iter().map(Finding::general).collect(),
        summary: format!(
            "{} bajtov, knižníc {}",
            bytes.len(),
            image.libraries().count()
        ),
    })
}

/// Údaje o programe, na ktorých záleží.
#[derive(Debug, PartialEq, Eq)]
struct Image {
    machine: u16,
    file_flags: u16,
    subsystem: u16,
    characteristics: u16,
    /// `DependentLoadFlags` a `GuardFlags`; bez tabuľky Load Config chýbajú.
    load_config: Option<(u16, u32)>,
    /// Knižnice, ktoré Windows načíta pri štarte.
    at_start: Vec<String>,
    /// Knižnice, ktoré sa načítajú až pri prvom použití.
    delayed: Vec<String>,
}

impl Image {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let file = Bytes(bytes);
        if file.slice(0, 2)? != b"MZ" {
            return Err("nie je to program pre Windows (chýba MZ)".to_owned());
        }
        let pe = file.u32(0x3c)? as usize;
        if file.slice(pe, 4)? != b"PE\0\0" {
            return Err("nie je to program pre Windows (chýba PE)".to_owned());
        }
        let coff = add(pe, 4)?;
        let section_count = file.u16(add(coff, 2)?)? as usize;
        let optional_size = file.u16(add(coff, 16)?)? as usize;
        let optional = add(coff, 20)?;
        let magic = file.u16(optional)?;
        if magic != MAGIC_PE32_PLUS {
            return Err(format!("program nie je 64-bitový (formát {magic:#06x})"));
        }
        let layout = Layout {
            file,
            headers: file.u32(add(optional, 60)?)? as usize,
            sections: add(optional, optional_size)?,
            section_count,
        };
        let directory_count = file.u32(add(optional, 108)?)? as usize;
        let directory = |index: usize| -> Result<Option<u32>, String> {
            if index >= directory_count {
                return Ok(None);
            }
            let address = file.u32(add(optional, 112 + 8 * index)?)?;
            Ok((address != 0).then_some(address))
        };

        let load_config = match directory(DIRECTORY_LOAD_CONFIG)? {
            Some(address) => layout.load_config(address)?,
            None => None,
        };
        let (mut at_start, mut delayed) = (Vec::new(), Vec::new());
        // Záznam bežnej knižnice má 20 bajtov a názov na pozícii 12, oneskorenej 32 a 4.
        for (index, size, name, libraries) in [
            (DIRECTORY_IMPORT, 20, 12, &mut at_start),
            (DIRECTORY_DELAY_IMPORT, 32, 4, &mut delayed),
        ] {
            if let Some(address) = directory(index)? {
                layout.library_names(address, size, name, libraries)?;
            }
        }
        Ok(Self {
            machine: file.u16(coff)?,
            file_flags: file.u16(add(coff, 18)?)?,
            subsystem: file.u16(add(optional, 68)?)?,
            characteristics: file.u16(add(optional, 70)?)?,
            load_config,
            at_start,
            delayed,
        })
    }

    fn libraries(&self) -> impl Iterator<Item = &String> {
        self.at_start.iter().chain(&self.delayed)
    }

    fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut require = |ok: bool, message: String| {
            if !ok {
                problems.push(format!("Zora.exe: {message}"));
            }
        };
        require(
            self.machine == MACHINE_X64,
            format!("nie je pre procesory x64 (typ {:#06x})", self.machine),
        );
        require(
            self.subsystem == SUBSYSTEM_GUI,
            format!("nie je okenný program (podsystém {})", self.subsystem),
        );
        for (flag, name) in CHARACTERISTICS {
            require(self.characteristics & flag != 0, format!("chýba {name}"));
        }
        require(
            self.file_flags & RELOCATIONS_STRIPPED == 0,
            "nemá údaje na presun v pamäti, ASLR by nefungovalo".to_owned(),
        );
        match self.load_config {
            None => require(false, "chýba tabuľka Load Config s ochranami".to_owned()),
            Some((search, guard)) => {
                require(
                    search == SEARCH_SYSTEM32,
                    format!(
                        "knižnice sa nehľadajú iba v System32 (DependentLoadFlags {search:#06x})"
                    ),
                );
                let needed = GUARD_INSTRUMENTED | GUARD_TABLE;
                require(
                    guard & needed == needed,
                    format!("Control Flow Guard nie je úplný (GuardFlags {guard:#010x})"),
                );
            }
        }
        require(
            self.libraries().next().is_some(),
            "nenašla sa žiadna knižnica, súbor je poškodený alebo zabalený".to_owned(),
        );
        for library in self.libraries() {
            require(
                !is_visual_c_runtime(library),
                format!("potrebuje {library}, ktorá na čistom Windows chýba"),
            );
        }
        for library in &self.at_start {
            let name = library.to_ascii_lowercase();
            require(
                SAFE_AT_START.contains(&name.as_str())
                    || name.starts_with(API_SET)
                    || is_visual_c_runtime(&name),
                format!(
                    "{library} sa načíta už pri štarte a mohla by vtiahnuť podstrčenú knižnicu"
                ),
            );
        }
        problems
    }
}

/// Knižnice Visual C++, ktoré nie sú súčasťou Windows. `msvcrt.dll` súčasťou je.
fn is_visual_c_runtime(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["vcruntime", "msvcp", "concrt", "vccorlib"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || name
            .strip_prefix("msvcr")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Rozloženie súboru: prevod adresy v pamäti na miesto v súbore.
struct Layout<'a> {
    file: Bytes<'a>,
    headers: usize,
    sections: usize,
    section_count: usize,
}

impl Layout<'_> {
    fn offset(&self, address: u32) -> Result<usize, String> {
        let address = address as usize;
        if address < self.headers {
            return Ok(address);
        }
        for index in 0..self.section_count {
            let section = add(self.sections, 40 * index)?;
            let start = self.file.u32(add(section, 12)?)? as usize;
            let size = self.file.u32(add(section, 16)?)? as usize;
            let raw = self.file.u32(add(section, 20)?)? as usize;
            if let Some(inside) = address.checked_sub(start)
                && inside < size
            {
                return add(raw, inside);
            }
        }
        Err(format!(
            "poškodený súbor: adresa {address:#x} nie je v žiadnej časti"
        ))
    }

    /// Tabuľka môže byť v starších programoch kratšia; vtedy ochrany chýbajú.
    fn load_config(&self, address: u32) -> Result<Option<(u16, u32)>, String> {
        let start = self.offset(address)?;
        if self.file.u32(start)? < 148 {
            return Ok(None);
        }
        let search = self.file.u16(add(start, 78)?)?;
        let guard = self.file.u32(add(start, 144)?)?;
        Ok(Some((search, guard)))
    }

    fn library_names(
        &self,
        address: u32,
        record_size: usize,
        name_position: usize,
        out: &mut Vec<String>,
    ) -> Result<(), String> {
        let mut record = self.offset(address)?;
        // zoznam končí záznamom bez názvu
        loop {
            let name = self.file.u32(add(record, name_position)?)?;
            if name == 0 {
                return Ok(());
            }
            out.push(self.file.text(self.offset(name)?)?);
            record = add(record, record_size)?;
        }
    }
}

/// Čítanie čísel zo súboru; nič mimo jeho konca.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn slice(self, start: usize, length: usize) -> Result<&'a [u8], String> {
        self.0
            .get(start..add(start, length)?)
            .ok_or_else(|| "poškodený súbor: údaje končia priskoro".to_owned())
    }

    fn u16(self, start: usize) -> Result<u16, String> {
        let bytes = self.slice(start, 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(self, start: usize) -> Result<u32, String> {
        let bytes = self.slice(start, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Text ukončený nulou.
    fn text(self, start: usize) -> Result<String, String> {
        let rest = self.0.get(start..).unwrap_or_default();
        let end = rest.iter().position(|b| *b == 0);
        let end = end.ok_or_else(|| "poškodený súbor: názov nemá koniec".to_owned())?;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    }
}

/// Súčet, ktorý pri podvrhnutých číslach nepretečie.
fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b)
        .ok_or_else(|| "poškodený súbor: príliš veľké číslo".to_owned())
}

#[cfg(test)]
mod tests;
