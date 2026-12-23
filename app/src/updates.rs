//! Nová verzia ZORY v okne: kedy sa smie zisťovať, čo sa povie človeku a kam sa súbor uloží. Čomu
//! veriť, rozhoduje `zora-update`. Bežiaci program sa nikdy nevymieňa, nový súbor spustí človek.
//!
//! Volajú to iba príkazy okna. Beh bez otázok o tom nevie.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::State;
use zora_core::catalog::Catalog;
use zora_core::programs::Day;
use zora_core::release::{Architecture, Version};
use zora_core::signed::Keys;
use zora_core::stamp::embedded_keys;
use zora_update::{Answer, GoOn, Memory, Updater, World};

use crate::program::Program;
use crate::run::{self, Host, WAITS};
use crate::view::Updates;
use crate::{Work, diary, site};

const NO_KEYS: &str = "Táto zostava nemá nastavené podpisové kľúče, preto novú verziu nezisťuje.";
const ELEVATED: &str = "ZORA beží s právami správcu, preto novú verziu nezisťuje.";
const BUSY: &str = "ZORA teraz pracuje alebo čaká na reštart. Skús to potom.";
const NEWEST: &str = "Máš najnovšiu verziu.";

/// Profil zakázal zisťovanie pre toto spustenie.
#[derive(Debug, Default)]
pub struct Forbidden(AtomicBool);

impl Forbidden {
    /// Riadi sa načítaným profilom. Povoliť, čo konto zakázalo, profil nevie.
    pub fn follow(&self, updates: Option<bool>) {
        if let Some(on) = updates {
            self.0.store(!on, Ordering::Relaxed);
        }
    }

    /// Či ZORA smie novú verziu zisťovať sama.
    pub fn is_on(&self, data: &Path) -> bool {
        !self.0.load(Ordering::Relaxed) && Memory::read(data).on
    }
}

/// Čo okno ukáže po zisťovaní.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Look {
    /// Riadok nad voľbami, ak je čo oznámiť.
    pub news: Option<String>,
    /// Či sa oznámená verzia dá stiahnuť.
    pub ready: bool,
    /// Odpoveď v Nastaveniach.
    pub text: String,
    /// Kedy ju ZORA naposledy zistila.
    pub checked: Option<u32>,
}

fn keys() -> Result<Keys, &'static str> {
    let keys = embedded_keys().map_err(|_| NO_KEYS)?;
    if keys.as_slice().is_empty() {
        return Err(NO_KEYS);
    }
    Ok(keys)
}

/// Prečo sa nová verzia zisťovať nedá, nech človek nastaví čokoľvek.
fn problem(elevated: bool) -> Option<&'static str> {
    if elevated {
        Some(ELEVATED)
    } else {
        keys().err()
    }
}

/// Stav pre Nastavenia po otvorení okna.
pub fn state(data: Option<&Path>, elevated: bool) -> Updates {
    let memory = data.map(Memory::read);
    Updates {
        problem: problem(elevated),
        on: memory.as_ref().is_some_and(|memory| memory.on),
        checked: memory.and_then(|memory| memory.checked),
    }
}

/// Či posledný beh ešte čaká na reštart počítača, aj keď ho urobilo iné okno.
pub fn waits(data: &Path) -> bool {
    let mark = data.join(WAITS);
    let time = fs::symlink_metadata(&mark).and_then(|about| about.modified());
    match time {
        Err(_) => false,
        Ok(time) if site::restarted_since(time) => {
            let _ = fs::remove_file(mark);
            false
        }
        Ok(_) => true,
    }
}

/// Pripraví zisťovanie. Kým ZORA pracuje, tu alebo v inom okne, alebo čaká na reštart, neurobí nič;
/// keď začne pracovať medzitým, sťahovanie sa zastaví.
fn with<T>(
    host: &Host<'_>,
    work: &Work,
    keys: &Keys,
    world: &dyn World,
    act: impl FnOnce(&Updater<'_>, GoOn<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
    if !work.is_idle() || waits(data) {
        return Err(BUSY.to_owned());
    }
    // Zámok sa hneď pustí, sťahovanie iné okno nezdrží.
    drop(run::lock(host)?);
    let running = env!("CARGO_PKG_VERSION").to_owned();
    let updater = Updater {
        world,
        keys,
        running: Version::try_from(running)?,
        architecture: if cfg!(target_arch = "aarch64") {
            Architecture::Arm64
        } else {
            Architecture::X64
        },
        data,
    };
    act(&updater, &|| work.is_idle()).map_err(|reason| {
        if work.is_idle() {
            reason
        } else {
            BUSY.to_owned()
        }
    })
}

/// Celá veta: čo sa nepodarilo a prečo.
fn sentence(what: &str, reason: &str) -> String {
    format!("{what}: {}.", reason.trim_end_matches('.'))
}

/// Zistí novú verziu; `asked` znamená, že si to človek vypýtal tlačidlom.
pub fn look(
    host: &Host<'_>,
    work: &Work,
    forbidden: &Forbidden,
    keys: &Keys,
    world: &dyn World,
    asked: bool,
) -> Result<Look, String> {
    let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
    if !asked && !forbidden.is_on(data) {
        return Ok(Look::default());
    }
    let answer = with(host, work, keys, world, |updater, go_on| {
        if asked {
            updater.look_now(Day::today(), go_on)
        } else {
            updater.look(Day::today(), go_on)
        }
    });
    let answer = match answer {
        // Bez internetu alebo počas práce človeka netreba vyrušiť, zistí sa to nabudúce.
        Err(reason) if !asked => {
            diary::foreign("nová verzia sa nezistila: ", &reason);
            Answer::Nothing
        }
        Err(reason) => return Err(sentence("Nová verzia sa nezistila", &reason)),
        Ok(answer) => answer,
    };
    let news = match answer {
        Answer::Nothing => None,
        Answer::New(version) => Some(format!("Je nová verzia {version}.")),
        Answer::ByHand => Some(
            "Je nová verzia. Táto ZORA si ju stiahnuť nevie, stiahni ju zo stránky projektu."
                .to_owned(),
        ),
    };
    Ok(Look {
        ready: matches!(answer, Answer::New(_)),
        text: news.clone().unwrap_or_else(|| NEWEST.to_owned()),
        news,
        checked: Memory::read(data).checked,
    })
}

#[cfg(windows)]
fn world() -> Result<&'static dyn World, String> {
    Ok(&zora_update::windows::ThisWorld)
}

#[cfg(not(windows))]
fn world() -> Result<&'static dyn World, String> {
    Err("Novú verziu vie ZORA zistiť iba vo Windows.".to_owned())
}

#[cfg(windows)]
fn downloads() -> Option<std::path::PathBuf> {
    zora_win::security::downloads().ok()
}

#[cfg(not(windows))]
fn downloads() -> Option<std::path::PathBuf> {
    None
}

/// Zistí, či vyšla nová verzia. Bez `asked` najviac raz za deň.
#[tauri::command(async)]
pub fn check_version(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
    forbidden: State<'_, Forbidden>,
    asked: bool,
) -> Result<Look, String> {
    diary::command("check_version", &[], || {
        if let Some(problem) = problem(program.is_elevated()) {
            return if asked {
                Err(problem.to_owned())
            } else {
                Ok(Look::default())
            };
        }
        let (keys, world) = (keys()?, world()?);
        program.with(&catalog, 0, |_, host| {
            look(host, &work, &forbidden, &keys, world, asked)
        })?
    })
}

/// Stiahne novú verziu, overí ju a ukáže v Prieskumníkovi. Ktorá to je, určuje podpísaný zoznam, nie
/// stránka. Vráti, čo má človek urobiť.
#[tauri::command(async)]
pub fn fetch_version(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    work: State<'_, Work>,
) -> Result<String, String> {
    diary::command("fetch_version", &[], || {
        if let Some(problem) = problem(program.is_elevated()) {
            return Err(problem.to_owned());
        }
        let (keys, world) = (keys()?, world()?);
        let path = program.with(&catalog, 0, |_, host| {
            let folders: Vec<_> = host.beside.clone().into_iter().chain(downloads()).collect();
            with(host, &work, &keys, world, |updater, go_on| {
                updater.fetch(Day::today(), &folders, go_on)
            })
            .map_err(|reason| sentence("Nová verzia sa nestiahla", &reason))
        })??;
        if let Err(error) = crate::show(&path) {
            diary::trouble("priečinka s novou verziou", &error);
        }
        Ok(format!(
            "Nová ZORA je stiahnutá a overená: {}. Zatvor toto okno a odteraz spúšťaj ju, starý súbor \
             potom zmaž.",
            path.display()
        ))
    })
}

/// Túto verziu už nepripomínať. Ktorá to je, vie pamäť konta.
#[tauri::command(async)]
pub fn skip_version(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
) -> Result<(), String> {
    diary::command("skip_version", &[], || {
        remember(&program, &catalog, |memory| memory.skipped = memory.seen)
    })
}

/// Zapne alebo vypne zisťovanie novej verzie a zapamätá si to pre konto.
#[tauri::command(async)]
pub fn keep_checking(
    program: State<'_, Program>,
    catalog: State<'_, Catalog>,
    forbidden: State<'_, Forbidden>,
    on: bool,
) -> Result<(), String> {
    diary::command("keep_checking", &[], || {
        forbidden.follow(Some(on));
        remember(&program, &catalog, |memory| memory.on = on)
    })
}

fn remember(
    program: &Program,
    catalog: &Catalog,
    act: impl FnOnce(&mut Memory),
) -> Result<(), String> {
    program.with(catalog, 0, |_, host| {
        let data = host.data.as_deref().ok_or("Priečinok konta chýba.")?;
        Memory::change(data, act).map(drop)
    })?
}

/// Otvorí v prehliadači stránku posledného vydania. Adresu pozná iba program.
#[tauri::command(async)]
pub fn show_release() -> Result<(), String> {
    diary::command("show_release", &[], open_release)
}

#[cfg(windows)]
fn open_release() -> Result<(), String> {
    zora_win::shell::open_release().map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn open_release() -> Result<(), String> {
    Err("Prehliadač otvorí ZORA iba vo Windows.".to_owned())
}
