//! Hľadanie citlivých údajov v jednom riadku textu.
//!
//! Vlastné jednoduché pravidlá namiesto knižnice na regulárne výrazy. Radšej nahlásia niečo
//! navyše, než by niečo prehliadli; výnimky sú iba tie, ktoré sú opísané pri pravidlách.

use std::net::{Ipv4Addr, Ipv6Addr};

/// Druh textu. Podľa neho sa líši, čo môže byť falošný poplach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Bežný text alebo nastavenia.
    Text,
    /// Zdrojový kód: heslo je v ňom iba text v úvodzovkách, inak ide o názvy premenných.
    Code,
    /// `Cargo.lock`: vytvára ho cargo, čísla a odtlačky v ňom nie sú adresy ani heslá.
    Lock,
}

/// Nájdený údaj. Hodnotu zámerne neobsahuje.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// Stĺpec, počítaný od 1.
    pub column: usize,
    /// Čo sa našlo.
    pub what: What,
}

/// Druh nájdeného údaja.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Ipv4,
    Ipv6,
    Mac,
    Email,
    NetworkPath,
    UserPath,
    DeveloperPath,
    Secret,
    PrivateKey,
}

impl What {
    /// Vysvetlenie pre človeka.
    pub fn message(self) -> &'static str {
        match self {
            Self::Ipv4 => "adresa IPv4; použi dokumentačnú, napríklad 192.0.2.1",
            Self::Ipv6 => "adresa IPv6; použi dokumentačnú, napríklad 2001:db8::1",
            Self::Mac => "adresa MAC sieťovej karty",
            Self::Email => "e-mailová adresa; použi example.com",
            Self::NetworkPath => r"sieťová cesta; ako vzor použi \\server\adresar",
            Self::UserPath => "cesta s menom konta; povolené sú iba Public a Default",
            Self::DeveloperPath => "cesta z počítača vývojára",
            Self::Secret => "pravdepodobné heslo alebo prístupový kľúč",
            Self::PrivateKey => "súkromný kľúč",
        }
    }
}

/// Nájde všetky citlivé údaje v riadku.
pub fn scan(line: &str, kind: Kind) -> Vec<Hit> {
    let chars: Vec<char> = line.chars().collect();
    let mut hits = Vec::new();
    let mut add = |index: usize, what: What| {
        let hit = Hit {
            column: index + 1,
            what,
        };
        if !hits.contains(&hit) {
            hits.push(hit);
        }
    };
    if kind != Kind::Lock {
        ipv4(&chars, &mut add);
        ipv6(&chars, &mut add);
        mac(&chars, &mut add);
        secrets(&chars, kind, &mut add);
    }
    emails(&chars, &mut add);
    network_paths(&chars, &mut add);
    local_paths(&chars, &mut add);
    private_keys(line, &mut add);
    hits
}

type Add<'a> = &'a mut dyn FnMut(usize, What);

// ---- adresy ----

fn ipv4(chars: &[char], add: Add) {
    for (start, end) in runs(chars, |c| c.is_ascii_digit() || c == '.') {
        let text: String = chars[start..end].iter().collect();
        let start = start + text.len() - text.trim_start_matches('.').len();
        // Štandardná knižnica odmietne iný počet častí, čísla nad 255 aj nuly na začiatku.
        let Ok(address) = text.trim_matches('.').parse::<Ipv4Addr>() else {
            continue;
        };
        let allowed = address == Ipv4Addr::LOCALHOST
            || address.is_unspecified()
            || address.is_documentation();
        // Súkromná adresa sa hlási vždy, verejná nie tam, kde ide zjavne o číslo verzie.
        let looks_like_version = !address.is_private() && is_version(chars, start);
        if !allowed && !looks_like_version {
            add(start, What::Ipv4);
        }
    }
}

/// Či je číslo na danom mieste verziou: `v1.2.3.4`, `balik-1.2.3.4`, `version="1.2.3.4"`…
fn is_version(chars: &[char], start: usize) -> bool {
    let before = |n: usize| start.checked_sub(n).map(|i| chars[i]);
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    match before(1) {
        Some('v' | 'V') if !letter(before(2)) => return true,
        Some('-') if letter(before(2)) => return true,
        _ => {}
    }
    let near: String = chars[start.saturating_sub(40)..start].iter().collect();
    let near = near.to_lowercase();
    ["version", "verzi", "knižnic"]
        .iter()
        .any(|word| near.contains(word))
}

fn ipv6(chars: &[char], add: Add) {
    let is_part = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    for (start, end) in runs(chars, is_part) {
        let Some(start) = whole_word_start(chars, start, end, ':') else {
            continue;
        };
        if chars.get(end).is_some_and(|c| is_word(*c)) {
            continue;
        }
        let text: String = chars[start..end].iter().collect();
        let mut text = text.trim_end_matches('.');
        // dvojbodka za adresou patrí vete, dve dvojbodky patria adrese
        if text.ends_with(':') && !text.ends_with("::") {
            text = &text[..text.len() - 1];
        }
        let Ok(address) = text.parse::<Ipv6Addr>() else {
            continue;
        };
        let [first, second, ..] = address.segments();
        let documentation = (first == 0x2001 && second == 0x0db8) || first & 0xfff0 == 0x3ff0;
        // Skutočné adresy majú prvú skupinu úplnú; `::1` a zápisy ako `1::2` v kóde ju nemajú.
        if first >= 0x1000 && !documentation {
            add(start, What::Ipv6);
        }
    }
}

fn mac(chars: &[char], add: Add) {
    for (separator, count, length) in [(':', 6, 2), ('-', 6, 2), ('.', 3, 4)] {
        for (start, end) in runs(chars, |c| c.is_ascii_hexdigit() || c == separator) {
            let Some(mut start) = whole_word_start(chars, start, end, separator) else {
                continue;
            };
            if chars.get(end).is_some_and(|c| is_word(*c)) {
                continue;
            }
            while start < end && chars[start] == separator {
                start += 1;
            }
            let text: String = chars[start..end].iter().collect();
            let text = text.trim_end_matches(separator).to_lowercase();
            let parts: Vec<&str> = text.split(separator).collect();
            if parts.len() != count || parts.iter().any(|p| p.len() != length) {
                continue;
            }
            let bare = parts.concat();
            // tri skupiny samých číslic s bodkami sú skôr číslo než adresa
            let number = separator == '.' && bare.bytes().all(|b| b.is_ascii_digit());
            let meaningless = bare.bytes().all(|b| b == b'0') || bare.bytes().all(|b| b == b'f');
            let documentation = bare.starts_with("00005e0053");
            if !number && !meaningless && !documentation {
                add(start, What::Mac);
            }
        }
    }
}

/// Ak pred úsekom stojí písmeno (`adresa:fe80…`, kde „a“ je tiež šestnástková číslica), adresa
/// môže začínať až za prvým oddeľovačom. Zápis `std::fs` adresou nie je.
fn whole_word_start(chars: &[char], start: usize, end: usize, separator: char) -> Option<usize> {
    if start == 0 || !is_word(chars[start - 1]) {
        return Some(start);
    }
    let first = (start..end).find(|&i| chars[i] == separator)?;
    let next = first + 1;
    (next < end && chars[next] != separator).then_some(next)
}

// ---- e-maily ----

fn emails(chars: &[char], add: Add) {
    for at in (0..chars.len()).filter(|&i| chars[i] == '@') {
        let start = back_while(chars, at, |c| {
            c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')
        });
        let end = forward_while(chars, at + 1, |c| {
            c.is_alphanumeric() || matches!(c, '.' | '-')
        });
        let local: String = chars[start..at].iter().collect();
        let domain: String = chars[at + 1..end].iter().collect();
        let domain = domain.trim_end_matches(['.', '-']).to_lowercase();
        let labels: Vec<&str> = domain.split('.').collect();
        let top = labels[labels.len() - 1];
        let is_address = !local.trim_matches('.').is_empty()
            && labels.len() >= 2
            && labels.iter().all(|label| !label.is_empty())
            && top.chars().count() >= 2
            && top.chars().all(char::is_alphabetic);
        // obrázok s dvojnásobným rozlíšením sa volá nazov@2x.png
        let is_image = matches!(top, "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico");
        if is_address && !is_image && !is_allowed_email(&local, &labels) {
            add(start, What::Email);
        }
    }
}

fn is_allowed_email(local: &str, labels: &[&str]) -> bool {
    let local = local.to_lowercase();
    let top = labels[labels.len() - 1];
    let second = labels[labels.len() - 2];
    matches!(local.as_str(), "noreply" | "no-reply")
        || labels.ends_with(&["users", "noreply", "github", "com"])
        || second == "example"
        || matches!(top, "example" | "invalid" | "test")
        // adresa repozitára, nie schránka: git@github.com:meno/projekt
        || (local == "git" && labels == ["github", "com"])
}

// ---- cesty ----

fn network_paths(chars: &[char], add: Add) {
    for (start, end) in runs(chars, |c| c == '\\') {
        // V kóde a v JSON je každá lomka zdvojená: \\\\server\\adresar.
        let step = match end - start {
            2 => 1,
            4 => 2,
            _ => continue,
        };
        // Lomky uprostred cesty (C:\\Users, SOFTWARE\\Policies) nie sú začiatok sieťovej cesty.
        if start > 0 && (is_word(chars[start - 1]) || matches!(chars[start - 1], ':' | '%' | '}')) {
            continue;
        }
        let mut position = end;
        if matches!(chars.get(position), Some('?' | '.')) {
            // dlhý zápis \\?\UNC\server\adresar
            let Some(after) = skip_slashes(chars, position + 1, step) else {
                continue;
            };
            let (marker, marker_end) = path_part(chars, after);
            let Some(after) = skip_slashes(chars, marker_end, step) else {
                continue;
            };
            if !marker.eq_ignore_ascii_case("unc") {
                continue;
            }
            position = after;
        }
        let (server, server_end) = path_part(chars, position);
        let Some(share_start) = skip_slashes(chars, server_end, step) else {
            continue;
        };
        let (share, _) = path_part(chars, share_start);
        if server.is_empty() || share.is_empty() {
            continue;
        }
        // bodka na konci patrí vete
        let share = share.trim_end_matches('.');
        let allowed =
            server.eq_ignore_ascii_case("server") && share.eq_ignore_ascii_case("adresar");
        if !allowed {
            add(start, What::NetworkPath);
        }
    }
    for scheme in ["smb://", "cifs://", "file://"] {
        for start in find_all(chars, scheme) {
            let (server, _) = path_part(chars, start + scheme.len());
            let server = server.to_lowercase();
            if !matches!(server.as_str(), "" | "server" | "localhost") {
                add(start, What::NetworkPath);
            }
        }
    }
}

fn local_paths(chars: &[char], add: Add) {
    let slash = |c: char| c == '\\' || c == '/';
    for (start, end) in runs(chars, slash) {
        let (folder, folder_end) = path_part(chars, end);
        let (name, _) = path_part(chars, forward_while(chars, folder_end, slash));
        let has_name = !name.is_empty() && chars.get(folder_end).is_some_and(|c| slash(*c));
        let backslash = chars[start] == '\\';
        // `/users/meno` malými písmenami býva v adresách webov, cesta vo Windows veľkosť nerozlišuje
        let users = if backslash {
            folder.eq_ignore_ascii_case("users")
        } else {
            folder == "Users"
        };
        let shared = name.eq_ignore_ascii_case("public") || name.eq_ignore_ascii_case("default");
        let drive = drive_before(chars, start);
        if users && has_name && !shared {
            add(end, What::UserPath);
        } else if drive.is_some_and(|d| d != 'c') && folder.chars().count() >= 2 {
            // Na iných diskoch než C: nemá ZORA nič svoje, taká cesta je z cudzieho počítača.
            add(start - 2, What::DeveloperPath);
        } else if folder == "home"
            && !backslash
            && has_name
            && (start == 0 || !(is_word(chars[start - 1]) || chars[start - 1] == '.'))
        {
            add(start, What::DeveloperPath);
        }
    }
}

/// Písmeno disku (malé), ak je tesne pred lomkou `X:`.
fn drive_before(chars: &[char], slash: usize) -> Option<char> {
    let letter = *chars.get(slash.checked_sub(2)?)?;
    let alone = slash < 3 || !is_word(chars[slash - 3]);
    (chars[slash - 1] == ':' && letter.is_ascii_alphabetic() && alone)
        .then(|| letter.to_ascii_lowercase())
}

/// Preskočí presne `count` opačných lomiek.
fn skip_slashes(chars: &[char], start: usize, count: usize) -> Option<usize> {
    (forward_while(chars, start, |c| c == '\\') == start + count).then_some(start + count)
}

/// Jedna časť cesty: jej text a miesto za ňou.
fn path_part(chars: &[char], start: usize) -> (String, usize) {
    let end = forward_while(chars, start, |c| {
        c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '$')
    });
    let start = start.min(chars.len());
    (chars[start..end].iter().collect(), end)
}

// ---- heslá a kľúče ----

/// Názvy, za ktorými nasleduje tajný údaj.
const SECRET_NAMES: &[&str] = &[
    "heslo",
    "password",
    "passwd",
    "passphrase",
    "pwd",
    "secret",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "access_key",
    "private_key",
];

/// Úvodné riadky súkromných kľúčov: bežný PEM a podpisový nástroj minisign. Obe časti musia byť
/// na jednom riadku, preto sú tu na dvoch.
const PRIVATE_KEY_MARKS: &[[&str; 2]] = &[
    [
        "-----BEGIN", //
        "PRIVATE KEY",
    ],
    [
        "untrusted comment:", //
        "secret key",
    ],
];

/// Začiatky prístupových kľúčov známych služieb a najmenší počet znakov za nimi.
const TOKEN_PREFIXES: &[(&str, usize)] = &[
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("glpat-", 20),
    ("sk-ant-", 20),
    ("AKIA", 16),
    ("AIza", 30),
    ("xoxb-", 20),
    ("xoxp-", 20),
];

fn secrets(chars: &[char], kind: Kind, add: Add) {
    for index in (0..chars.len()).filter(|&i| matches!(chars[i], ':' | '=')) {
        let name_end = back_while(chars, index, |c| matches!(c, ' ' | '"' | '\'' | '`'));
        let name_start = back_while(chars, name_end, |c| is_word(c) || c == '-');
        let name: String = chars[name_start..name_end].iter().collect();
        let name = name.to_lowercase();
        // odtlačok verejného kľúča v manifeste Windows nie je tajný
        let public = name.ends_with("publickeytoken");
        if public || !SECRET_NAMES.iter().any(|secret| name.ends_with(secret)) {
            continue;
        }
        let start = forward_while(chars, index + 1, |c| matches!(c, ' ' | '=' | '>'));
        if is_secret_value(chars, start, kind) {
            add(start, What::Secret);
        }
    }
    for (prefix, length) in TOKEN_PREFIXES {
        for start in find_all(chars, prefix) {
            let end = forward_while(chars, start + prefix.len(), |c| is_word(c) || c == '-');
            if end - start - prefix.len() >= *length {
                add(start, What::Secret);
            }
        }
    }
    // meno a heslo priamo v adrese: https://meno:heslo@server
    for start in find_all(chars, "://") {
        let start = start + 3;
        let end = forward_while(chars, start, |c| {
            !c.is_whitespace() && !matches!(c, '/' | '"' | '\'' | '<' | '>')
        });
        let authority: String = chars[start..end].iter().collect();
        if let Some((user, _)) = authority.rsplit_once('@')
            && let Some((_, password)) = user.split_once(':')
            && !is_placeholder(password)
        {
            add(start, What::Secret);
        }
    }
    // heslo Wi-Fi v exportovanom profile Windows
    for start in find_all(chars, "<keyMaterial>") {
        let value = start + "<keyMaterial>".len();
        if chars.get(value).is_some_and(|c| !matches!(c, '<' | '"')) {
            add(value, What::Secret);
        }
    }
}

fn is_secret_value(chars: &[char], start: usize, kind: Kind) -> bool {
    let Some(&first) = chars.get(start) else {
        return false;
    };
    if matches!(first, '"' | '\'' | '`') {
        let end = forward_while(chars, start + 1, |c| c != first);
        let value: String = chars[start + 1..end].iter().collect();
        // text s medzerami je veta v okne, nie heslo
        return end < chars.len()
            && value.chars().count() >= 4
            && !value.contains(char::is_whitespace)
            && !is_placeholder(&value);
    }
    if kind == Kind::Code {
        return false;
    }
    // Bez úvodzoviek sa heslo pozná podľa toho, že mieša písmená a číslice.
    let end = forward_while(chars, start, |c| !c.is_whitespace() && c != ',' && c != ';');
    let value: String = chars[start..end].iter().collect();
    value.chars().count() >= 6
        && value.chars().any(char::is_alphabetic)
        && value.chars().any(|c| c.is_ascii_digit())
        && !is_placeholder(&value)
}

fn is_placeholder(value: &str) -> bool {
    value.is_empty()
        || value.starts_with(['<', '$', '{', '[', '(', '%', '*', '.'])
        || SECRET_NAMES.contains(&value.to_lowercase().as_str())
}

fn private_keys(line: &str, add: Add) {
    if PRIVATE_KEY_MARKS
        .iter()
        .any(|[start, kind]| line.contains(start) && line.contains(kind))
    {
        add(0, What::PrivateKey);
    }
}

// ---- pomôcky ----

/// Najdlhšie súvislé úseky znakov, ktoré spĺňajú podmienku.
fn runs(chars: &[char], accept: impl Fn(char) -> bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let end = forward_while(chars, index, &accept);
        if end > index {
            found.push((index, end));
        }
        index = end + 1;
    }
    found
}

fn forward_while(chars: &[char], start: usize, accept: impl Fn(char) -> bool) -> usize {
    let start = start.min(chars.len());
    start + chars[start..].iter().take_while(|c| accept(**c)).count()
}

fn back_while(chars: &[char], end: usize, accept: impl Fn(char) -> bool) -> usize {
    let count = chars[..end]
        .iter()
        .rev()
        .take_while(|c| accept(**c))
        .count();
    end - count
}

/// Miesta, kde začína hľadaný text z ASCII znakov.
fn find_all(chars: &[char], text: &str) -> Vec<usize> {
    let text: Vec<char> = text.chars().collect();
    chars
        .windows(text.len())
        .enumerate()
        .filter(|(_, window)| *window == text)
        .map(|(index, _)| index)
        .collect()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests;
