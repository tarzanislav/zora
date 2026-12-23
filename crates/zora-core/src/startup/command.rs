//! Čo sa z príkazu alebo odkazu naozaj spúšťa. Iba číta text, žiadny súbor neotvára.

/// Súbor, o ktorý v príkaze ide.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Target {
    /// Cesta tak, ako je v príkaze.
    pub path: String,
    /// Názov súboru malými písmenami. Pri spúšťači, ktorý program aj aktualizuje, je to program.
    pub name: String,
}

/// Nájde súbor v príkaze: v úvodzovkách, po príponu `.exe`, inak po prvú medzeru.
pub(super) fn target(command: &str) -> Target {
    let command = command.trim();
    let (path, rest) = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
        None => {
            // Rovnaká dĺžka ako pôvodný text, takže miesta v ňom sedia.
            let lower = command.to_ascii_lowercase();
            let mut ends = lower
                .match_indices(".exe")
                .map(|(at, found)| at + found.len());
            let end = ends.find(|end| lower[*end..].chars().next().is_none_or(char::is_whitespace));
            let end = end.or_else(|| command.find(char::is_whitespace));
            command.split_at(end.unwrap_or(command.len()))
        }
    };
    let own = Target {
        path: path.to_owned(),
        name: file_name(path),
    };
    let word = |text: &str| {
        let text = text.trim_start();
        let end = |c: char| c == '"' || c == ',';
        match text.strip_prefix('"') {
            Some(quoted) => quoted.split(end).next().map(ToOwned::to_owned),
            None => {
                let end = |c: char| end(c) || c.is_whitespace();
                text.split(end).next().map(ToOwned::to_owned)
            }
        }
    };
    match own.name.as_str() {
        // Nástroj Windows, ktorý spustí funkciu z knižnice; ide o tú.
        "rundll32.exe" => {
            let path = word(rest).filter(|path| !path.is_empty());
            path.map_or(own, |path| Target {
                name: file_name(&path),
                path,
            })
        }
        "update.exe" => {
            let program = rest
                .split_once("--processStart")
                .and_then(|(_, rest)| word(rest));
            Target {
                name: program.map_or(own.name, |name| file_name(&name)),
                path: own.path,
            }
        }
        _ => own,
    }
}

fn file_name(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    let name = name.trim().to_lowercase();
    // Príponu programu Windows v príkaze nepotrebuje.
    if name.is_empty() || name.contains('.') {
        name
    } else {
        name + ".exe"
    }
}

/// Nahradí premenné prostredia, napríklad `%windir%`. Neznáma ostane, ako je.
pub fn expand(text: &str, known: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out += before;
        let value = after
            .split_once('%')
            .and_then(|(name, end)| Some((known(name)?, end)));
        match value {
            Some((value, end)) => {
                out += &value;
                rest = end;
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// Cieľ odkazu `.lnk`, ak vedie na súbor v tomto počítači. Tvar súboru opisuje Microsoft v dokumente
/// MS-SHLLINK. Poškodený odkaz a odkaz bez cesty sú `None`.
pub fn shortcut(bytes: &[u8]) -> Option<String> {
    const HEADER: usize = 0x4C;
    let number = |at: usize| {
        let bytes = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(bytes)).ok()
    };
    let flags = number(20).filter(|_| number(0) == Some(HEADER))?;
    // Zoznam označení má pred sebou svoju dĺžku; za ním sú údaje o ceste.
    let mut info = HEADER;
    if flags & 1 != 0 {
        let size = bytes.get(info..info + 2)?.try_into().ok()?;
        info += 2 + usize::from(u16::from_le_bytes(size));
    }
    let local = number(info + 8)? & 1 != 0;
    if flags & 2 == 0 || !local {
        return None;
    }
    // Od hlavičky dlhej 36 bajtov je tam cesta aj v UTF-16, inak iba v kódovaní počítača; z toho sa
    // spoľahlivo prečíta iba ASCII.
    let wide = number(info + 4)? >= 0x24;
    let text = |at: usize| {
        let start = info.checked_add(number(info + at)?)?;
        let bytes = bytes.get(start..)?;
        if wide {
            let units = bytes.as_chunks::<2>().0.iter();
            let units = units.map(|unit| u16::from_le_bytes(*unit));
            String::from_utf16(&units.take_while(|unit| *unit != 0).collect::<Vec<_>>()).ok()
        } else {
            let end = bytes.iter().position(|byte| *byte == 0)?;
            let text = bytes.get(..end).filter(|text| text.is_ascii())?;
            String::from_utf8(text.to_vec()).ok()
        }
    };
    let [base, rest] = if wide { [28, 32] } else { [16, 24] };
    Some(text(base)? + &text(rest)?)
}
