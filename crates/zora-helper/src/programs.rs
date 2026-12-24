//! Inštalácia a odinštalovanie programov v skrytej časti.
//!
//! Druhá strana pošle iba označenia a obsah v dĺžke, ktorú určuje zabudovaný zoznam. Obsah sa uloží
//! do chráneného priečinka, tam sa overí jeho odtlačok a až potom sa spustí s parametrami zo
//! zoznamu. Čo sa má inštalovať, potvrdí človek v okienku samotnej skrytej časti: okno bez práv mohol
//! ovládnuť iný program.

use std::io::{self, ErrorKind, Read};
use std::time::Duration;

use zora_core::programs::{
    Added, Day, Entry, Found, Identity, Kind, Presence, Program, uninstaller,
};

use crate::Link;
use crate::protocol::{ProgramReport, ProgramResult, Reply, send};

/// Najdlhší prenos jedného programu.
pub(crate) const TRANSFER: Duration = Duration::from_secs(10 * 60);

/// Po koľkých bajtoch sa obsah prenáša.
pub(crate) const CHUNK: usize = 64 * 1024;

/// Koľko minút smie trvať odinštalovanie.
pub(crate) const UNINSTALL_MINUTES: u32 = 15;

/// Čo je v počítači nainštalované. Iba číta, preto to používa aj okno.
pub trait Inventory {
    /// Nájde program medzi nainštalovanými.
    fn find(&self, identity: &Identity) -> Result<Option<Found>, String>;

    /// Prečíta jeden kľúč zoznamu nainštalovaných; `None`, keď tam nie je.
    fn entry(&self, entry: &Entry) -> Result<Option<Found>, String>;

    /// Programy, ktoré pridala ZORA: označenie a záznam.
    fn added(&self) -> Result<Vec<(String, Added)>, String>;

    /// Priečinky, v ktorých smie program ležať: `Program Files` a ten pre 32-bitové programy.
    fn roots(&self) -> Result<Vec<String>, String>;

    /// Premenné počítača, napríklad `ProgramData`, ktoré má prepísané konto, pod ktorým ZORA beží.
    fn overridden(&self) -> Result<Vec<String>, String>;

    /// Či v `Program Files` taký priečinok už je a nie je prázdny.
    fn is_used(&self, folder: &str) -> Result<bool, String>;
}

/// Čo skrytá časť na inštaláciu potrebuje od Windows.
pub trait Workshop: Inventory {
    /// Dnešný deň.
    fn today(&self) -> Day;

    /// Ukáže okienko s textom a počká na odpoveď. Kto neodpovie, nesúhlasil.
    fn confirm(&mut self, text: &str) -> Result<bool, String>;

    /// Obsadí inštalovanie iba pre túto ZORU a uprace, čo ostalo po páde predošlej. Kým z minula ešte
    /// pracuje inštalátor, je to chyba.
    fn open(&mut self) -> Result<(), String>;

    /// Najvyššie číslo zoznamu, s akým sa v počítači inštalovalo; nula, keď ešte s nijakým.
    fn newest_list(&self) -> Result<u32, String>;

    /// Zapamätá si číslo zoznamu.
    fn remember_list(&mut self, number: u32) -> Result<(), String>;

    /// Zapíše záznam o programe alebo ho zmaže.
    fn note(&mut self, id: &str, added: Option<&Added>) -> Result<(), String>;

    /// Nový prázdny chránený priečinok s náhodným názvom. Zanikne aj s hodnotou.
    fn vault(&mut self) -> Result<Box<dyn Vault>, String>;
}

/// Chránený priečinok: jeden súbor inštalátora a jeho dočasné súbory.
pub trait Vault {
    /// Založí v priečinku súbor.
    fn create(&mut self, name: &str) -> Result<(), String>;

    /// Pripíše bajty do súboru.
    fn write(&mut self, bytes: &[u8]) -> Result<(), String>;

    /// Dopíše súbor, odteraz ho drží proti zmene a vráti jeho odtlačok prečítaný z disku.
    fn seal(&mut self) -> Result<String, String>;

    /// Spustí a počká, kým všetko skončí, najviac `limit`.
    fn run(&mut self, launch: &Launch<'_>, limit: Duration) -> Result<Ended, String>;
}

/// Čo sa má spustiť. Cesty do systému a do chráneného priečinka doplní až Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch<'a> {
    /// Overený súbor v chránenom priečinku.
    Install(&'a Program),
    /// Odinštalovanie balíka MSI s týmto kódom.
    RemovePackage(String),
    /// Odinštalátor v `Program Files`.
    Remove {
        /// Celá cesta.
        path: String,
        /// Tiché parametre.
        parameters: String,
    },
}

impl Launch<'_> {
    /// Program, ktorý sa spustí, a jeho celý príkazový riadok. `file` je overený súbor v chránenom
    /// priečinku, `programs` je `Program Files` a `system` je systémový priečinok.
    pub fn command(&self, file: &str, programs: &str, system: &str) -> (String, String) {
        let installer = format!(r"{system}\msiexec.exe");
        let silent = "/qn /norestart REBOOT=ReallySuppress";
        match self {
            Self::Install(program) => {
                let parameters = program.parameters(&format!(r"{programs}\{}", program.folder));
                if program.kind == Kind::Msi {
                    let line =
                        format!(r#""{installer}" /i "{file}" {silent} ALLUSERS=1 {parameters}"#);
                    (installer, line)
                } else {
                    (file.to_owned(), format!(r#""{file}" {parameters}"#))
                }
            }
            Self::RemovePackage(code) => {
                let line = format!(r#""{installer}" /x {{{code}}} {silent}"#);
                (installer, line)
            }
            Self::Remove { path, parameters } => {
                (path.clone(), format!(r#""{path}" {parameters}"#))
            }
        }
    }
}

/// Ako sa spustený program skončil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Skončil sa s týmto kódom.
    Code(u32),
    /// Ani po limite neskončil. ZORA ho násilím neukončila.
    Running,
}

impl Ended {
    /// Či treba reštart, alebo prečo sa to nepodarilo.
    fn judge(self, what: &str) -> Result<bool, String> {
        match self {
            Self::Code(0) => Ok(false),
            // Úspech, ktorý sa dokončí až po reštarte.
            Self::Code(3010 | 1641) => Ok(true),
            Self::Code(1618) => {
                Err("práve beží iná inštalácia; počkaj, kým skončí, a skús to znova".to_owned())
            }
            Self::Code(code) => Err(format!("{what} skončil s chybou {code}")),
            Self::Running => Err(format!(
                "{what} neskončil načas. ZORA ho násilím neukončila, môže ešte pracovať"
            )),
        }
    }
}

/// Spojenie s oknom a jeho správy.
struct Window<'a> {
    link: &'a mut dyn Link,
    patience: Duration,
}

impl Window<'_> {
    fn send(&mut self, reply: &Reply) -> io::Result<()> {
        send(self.link, self.patience, reply)
    }

    fn report(&mut self, id: &str, report: ProgramReport) -> io::Result<()> {
        let program = id.to_owned();
        self.send(&Reply::Program(ProgramResult { program, report }))
    }

    /// Prevezme presne `size` bajtov. Vnútorná chyba je zlý zápis: vtedy sa obsah aj tak prečíta celý,
    /// aby sa dalo pokračovať ďalším programom. Vonkajšia znamená koniec spojenia.
    fn receive(&mut self, size: u64, vault: &mut dyn Vault) -> io::Result<Result<(), String>> {
        self.link.limit(TRANSFER);
        let mut buffer = vec![0; CHUNK];
        let mut left = size;
        let mut written = Ok(());
        while left > 0 {
            let part = usize::try_from(left).unwrap_or(CHUNK).min(CHUNK);
            let part = &mut buffer[..part];
            self.link.read_exact(part)?;
            left -= part.len() as u64;
            if written.is_ok() {
                written = vault.write(part);
            }
        }
        Ok(written)
    }
}

/// Nainštaluje programy jeden po druhom. Chyba jedného ostatným neprekáža. Keď okno zmizne,
/// rozbehnutá inštalácia sa dokončí a zapíše, ďalšia sa nezačne.
pub(crate) fn install(
    link: &mut dyn Link,
    patience: Duration,
    workshop: &mut dyn Workshop,
    number: u32,
    programs: &[&Program],
) -> io::Result<()> {
    let mut window = Window { link, patience };
    let mut chosen = Vec::new();
    for program in programs {
        match judge(workshop, program, workshop.today()) {
            None => chosen.push(*program),
            Some(report) => window.report(&program.id, report)?,
        }
    }
    if chosen.is_empty() {
        return Ok(());
    }
    let lines = chosen
        .iter()
        .map(|program| format!("{} – {}", program.title(), program.publisher));
    let question = format!(
        "ZORA nainštaluje pre všetky kontá v počítači:\n\n{}\n\nSedí to s tým, čo si vybral?",
        lines.collect::<Vec<_>>().join("\n")
    );
    let agreed = match newer_than_before(workshop, number) {
        Err(reason) => Err(reason),
        Ok(newer) => match agree(&mut window, workshop, &question)? {
            Ok(()) if newer => workshop.remember_list(number),
            agreed => agreed,
        },
    };
    if let Err(reason) = agreed {
        for program in chosen {
            window.report(&program.id, ProgramReport::Skipped(reason.clone()))?;
        }
        return Ok(());
    }
    let mut blocked = false;
    for program in chosen {
        if blocked {
            let reason = "predošlá inštalácia ešte neskončila".to_owned();
            window.report(&program.id, ProgramReport::Skipped(reason))?;
            continue;
        }
        // Kým človek odpovedal, mohla program nainštalovať iná ZORA alebo on sám.
        if let Some(report) = judge(workshop, program, workshop.today()) {
            window.report(&program.id, report)?;
            continue;
        }
        window.send(&Reply::Started(program.id.clone()))?;
        window.send(&Reply::Content(program.id.clone()))?;
        let mut vault = workshop.vault();
        let content = match &mut vault {
            Ok(vault) => {
                let created = vault.create(&program.file_name());
                let written = window.receive(program.size, &mut **vault)?;
                created
                    .and(written)
                    .and_then(|()| check(&mut **vault, program))
            }
            Err(reason) => {
                let reason = reason.clone();
                let _ = window.receive(program.size, &mut Nowhere)?;
                Err(reason)
            }
        };
        let report = match (content, vault) {
            (Ok(()), Ok(mut vault)) => run(workshop, &mut *vault, program, &mut blocked),
            (Err(reason), _) | (_, Err(reason)) => ProgramReport::Failed(reason),
        };
        window.report(&program.id, report)?;
    }
    Ok(())
}

/// Prečo sa program inštalovať nemá; `None`, keď sa má. Okno aj skrytá časť to posúdia rovnako.
pub fn judge(inventory: &dyn Inventory, program: &Program, today: Day) -> Option<ProgramReport> {
    let look = || {
        let found = inventory.find(&program.installed)?;
        if program.presence(found.as_ref()) != Presence::Missing {
            let version = found.and_then(|found| found.version);
            return Ok(Some(ProgramReport::Present(version)));
        }
        let age = program.age(today);
        if age.refuses() {
            return Ok(Some(ProgramReport::Skipped(age.to_string())));
        }
        if program.kind == Kind::Msi
            && let Err(reason) = check_variables(inventory)
        {
            return Ok(Some(ProgramReport::Skipped(reason)));
        }
        // Do priečinka po prerušenej inštalácii ZORY sa dá inštalovať znova, do cudzieho nie.
        let added = inventory.added()?;
        let own = added.iter().any(|(id, _)| *id == program.id);
        if !own && inventory.is_used(&program.folder)? {
            return Ok(Some(ProgramReport::Skipped(format!(
                "v Program Files už je priečinok {}, ale medzi nainštalovanými program nie je; ZORA \
                 cudzie súbory neprepisuje. Ak v ňom nič nepotrebuješ, zmaž ho",
                program.folder
            ))));
        }
        Ok(None)
    };
    look().unwrap_or_else(|reason: String| Some(ProgramReport::Failed(reason)))
}

/// Či konto nemá prepísané premenné počítača. Balík MSI vykonáva služba Windows Installer a tá sa nimi
/// riadi: účet systému by zapisoval tam, kam mu ukáže hociktorý program konta.
fn check_variables(inventory: &dyn Inventory) -> Result<(), String> {
    let names = inventory.overridden()?;
    if names.is_empty() {
        return Ok(());
    }
    Err(format!(
        "konto, ktoré dáva povolenie, má prepísanú systémovú premennú {}. Windows Installer by podľa \
         nej zapisoval na cudzie miesto. Do vyhľadávania v ponuke Štart napíš „premenné prostredia“, \
         otvor úpravu premenných pre svoje konto, túto zmaž a skús to znova",
        names.join(", ")
    ))
}

/// Či je tento zoznam novší než všetky, s ktorými sa v počítači inštalovalo. Starší je chyba: stará
/// ZORA by inak do vypršania ponúkala verzie, ktoré už novšia nahradila.
fn newer_than_before(workshop: &dyn Workshop, number: u32) -> Result<bool, String> {
    let newest = workshop.newest_list()?;
    if newest > number {
        return Err(
            "v tomto počítači už programy inštalovala novšia ZORA; použi radšej tú".to_owned(),
        );
    }
    Ok(newest < number)
}

/// Obsadí inštalovanie a opýta sa človeka. Vnútorná chyba je dôvod, prečo sa nič neurobí.
fn agree(
    window: &mut Window<'_>,
    workshop: &mut dyn Workshop,
    question: &str,
) -> io::Result<Result<(), String>> {
    if let Err(reason) = workshop.open() {
        return Ok(Err(reason));
    }
    window.send(&Reply::Confirming)?;
    Ok(match workshop.confirm(question) {
        Ok(true) => Ok(()),
        Ok(false) => Err("v okienku ZORY to nikto nepotvrdil".to_owned()),
        Err(reason) => Err(reason),
    })
}

fn check(vault: &mut dyn Vault, program: &Program) -> Result<(), String> {
    if vault.seal()? == program.sha256 {
        Ok(())
    } else {
        Err("prenesený súbor nie je ten, ktorý ZORA pozná; nespustil sa".to_owned())
    }
}

/// Spustí overený inštalátor a podľa zoznamu nainštalovaných povie, ako to dopadlo.
fn run(
    workshop: &mut dyn Workshop,
    vault: &mut dyn Vault,
    program: &Program,
    blocked: &mut bool,
) -> ProgramReport {
    let id = &program.id;
    // Kým sa obsah prenášal, mohlo sa konto zmeniť.
    if program.kind == Kind::Msi
        && let Err(reason) = check_variables(workshop)
    {
        return ProgramReport::Skipped(reason);
    }
    // Bez záznamu by sa po výpadku nevedelo, čo ZORA začala.
    if let Err(reason) = workshop.note(id, Some(&program.added(None))) {
        return ProgramReport::Failed(reason);
    }
    let limit = Duration::from_secs(u64::from(program.minutes) * 60);
    let ended = vault.run(&Launch::Install(program), limit);
    *blocked = ended == Ok(Ended::Running);
    let done = ended.and_then(|ended| ended.judge("inštalátor"));
    let found = match workshop.find(&program.installed) {
        Ok(found) => found,
        Err(reason) => return ProgramReport::Failed(reason),
    };
    let presence = program.presence(found.as_ref());
    let entry = (found.and_then(|found| found.entry)).filter(|entry| program.installs(entry));
    let own = entry.is_some();
    let noted = match entry {
        Some(entry) => workshop.note(id, Some(&program.added(Some(entry)))),
        // „Začaté“ ostane, iba ak po inštalátore niečo zostalo alebo ešte beží.
        None if !*blocked && workshop.is_used(&program.folder) == Ok(false) => {
            workshop.note(id, None)
        }
        None => Ok(()),
    };
    let there = "; medzi nainštalovanými však program je";
    match (done, presence, noted) {
        (Err(reason), Presence::Missing, _) => ProgramReport::Failed(reason),
        (Err(reason), _, _) => ProgramReport::Failed(reason + there),
        (Ok(_), Presence::Missing, _) => ProgramReport::Failed(
            "inštalátor chybu neohlásil, ale medzi nainštalovanými program nie je".to_owned(),
        ),
        (Ok(restart), Presence::Same, Ok(())) if own => ProgramReport::Installed { restart },
        (Ok(_), Presence::Same, Err(reason)) => ProgramReport::Failed(format!(
            "program je nainštalovaný, ale ZORA si to nezapísala a neskôr ho nebude vedieť \
             odinštalovať: {reason}"
        )),
        (Ok(_), _, _) => {
            ProgramReport::Failed("nainštalovala sa iná verzia, než sa čakalo".to_owned())
        }
    }
}

/// Odinštaluje programy, ktoré pridala ZORA. Iné označenie znamená koniec bez odpovede.
pub(crate) fn uninstall(
    link: &mut dyn Link,
    patience: Duration,
    workshop: &mut dyn Workshop,
    ids: &[String],
) -> io::Result<()> {
    let mut window = Window { link, patience };
    let added = match workshop.added() {
        Ok(added) => added,
        Err(reason) => return window.send(&Reply::Refused(reason)),
    };
    let mut chosen: Vec<&(String, Added)> = Vec::new();
    for id in ids {
        let known = added.iter().find(|(other, _)| other == id);
        let known = known.filter(|_| chosen.iter().all(|(other, _)| other != id));
        chosen.push(known.ok_or(ErrorKind::InvalidData)?);
    }
    if chosen.is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    let lines: Vec<&str> = chosen
        .iter()
        .map(|(_, added)| added.name.as_str())
        .collect();
    let question = format!(
        "ZORA odinštaluje programy, ktoré predtým pridala:\n\n{}\n\nTvoje súbory a nastavenia týchto \
         programov ostanú. Odinštalovať?",
        lines.join("\n")
    );
    let agreed = agree(&mut window, workshop, &question)?;
    let mut blocked = false;
    for (id, added) in chosen {
        let report = match &agreed {
            Err(reason) => ProgramReport::Skipped(reason.clone()),
            Ok(()) if blocked => {
                ProgramReport::Skipped("predošlé odinštalovanie ešte neskončilo".to_owned())
            }
            Ok(()) => {
                window.send(&Reply::Started(id.clone()))?;
                remove(workshop, id, added, &mut blocked).unwrap_or_else(ProgramReport::Failed)
            }
        };
        window.report(id, report)?;
    }
    Ok(())
}

/// Čo z programu, ktorý ZORA pridala, v počítači je.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Je medzi nainštalovanými.
    Listed(Found),
    /// Medzi nainštalovanými zo svojho priečinka nie je, ale priečinok prázdny nie je.
    Files,
    /// Nič.
    Gone,
}

/// Nájde program zo záznamu: podľa kľúča, a keď pod ním nie je (inštalácia sa prerušila alebo sa program
/// sám aktualizoval), podľa názvu. Prijme sa iba v priečinku zo záznamu: rovnaký program inde si
/// nainštaloval človek a ten sa odinštalovať nesmie.
pub fn resolve(inventory: &dyn Inventory, added: &Added) -> Result<Place, String> {
    let roots = inventory.roots()?;
    let own = |found: &Found| found.is_in(&roots, &added.folder);
    let entry = added.entry.as_ref();
    let found = entry.map_or(Ok(None), |entry| inventory.entry(entry))?;
    // Balík MSI určuje presne jeho kód a priečinok Windows k nemu zapíše iba niekedy.
    let found = match found.filter(|found| found.msi_code().is_some() || own(found)) {
        // Program iba pre jedno konto ZORA nepridala.
        None => {
            (inventory.find(&added.installed)?).filter(|found| found.entry.is_some() && own(found))
        }
        found => found,
    };
    Ok(match found {
        Some(found) => Place::Listed(found),
        None if inventory.is_used(&added.folder)? => Place::Files,
        None => Place::Gone,
    })
}

/// Čo má človek urobiť, keď z programu ostali iba súbory. Záznam o ňom ostáva.
pub fn only_files(added: &Added) -> String {
    format!(
        "v Program Files je priečinok {}, ale medzi nainštalovanými z neho ZORA program nenašla. Skús \
         ho nainštalovať znova a potom odinštalovať, alebo ho odinštaluj v Nastaveniach Windows \
         a priečinok zmaž",
        added.folder
    )
}

fn remove(
    workshop: &mut dyn Workshop,
    id: &str,
    added: &Added,
    blocked: &mut bool,
) -> Result<ProgramReport, String> {
    let found = match resolve(workshop, added)? {
        Place::Listed(found) => found,
        Place::Files => return Err(only_files(added)),
        Place::Gone => {
            workshop.note(id, None)?;
            return Ok(ProgramReport::Gone);
        }
    };
    let launch = match (found.msi_code(), &added.uninstall) {
        (Some(code), _) => Launch::RemovePackage(code.to_owned()),
        (None, Some(parameters)) => {
            let command = found.uninstall.as_deref().unwrap_or_default();
            let path = uninstaller(command, &workshop.roots()?, &added.folder).ok_or(
                "odinštalátor nie je v priečinku programu, preto ho ZORA nespustí; odinštaluj program \
                 v Nastaveniach Windows",
            )?;
            let parameters = parameters.clone();
            Launch::Remove { path, parameters }
        }
        (None, None) => return Err("program už neinštaluje Windows Installer".to_owned()),
    };
    if matches!(launch, Launch::RemovePackage(_)) {
        check_variables(workshop)?;
    }
    let limit = Duration::from_secs(u64::from(UNINSTALL_MINUTES) * 60);
    let ended = workshop.vault()?.run(&launch, limit)?;
    *blocked = ended == Ended::Running;
    let restart = ended.judge("odinštalátor")?;
    if matches!(resolve(workshop, added)?, Place::Listed(_)) {
        return Err(
            "odinštalátor chybu neohlásil, ale program medzi nainštalovanými ostal; zavri ho \
                    a skús to znova"
                .to_owned(),
        );
    }
    workshop.note(id, None)?;
    Ok(ProgramReport::Removed { restart })
}

/// Kam sa číta obsah, ktorý sa nemá kam uložiť.
struct Nowhere;

impl Vault for Nowhere {
    fn create(&mut self, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn write(&mut self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn seal(&mut self) -> Result<String, String> {
        Err(String::new())
    }

    fn run(&mut self, _: &Launch<'_>, _: Duration) -> Result<Ended, String> {
        Err(String::new())
    }
}

/// Pošle obsah programu presne v dĺžke zo zoznamu. Kratší alebo dlhší obsah je chyba a tá ukončí celé
/// spojenie, inak by si druhá strana ďalšiu správu pomýlila s obsahom.
pub(crate) fn send_content(
    link: &mut dyn Link,
    program: &Program,
    content: &mut dyn Read,
) -> io::Result<()> {
    link.limit(TRANSFER);
    let mut buffer = vec![0; CHUNK];
    let mut left = program.size;
    while left > 0 {
        let part = usize::try_from(left).unwrap_or(CHUNK).min(CHUNK);
        let part = &mut buffer[..part];
        content.read_exact(part)?;
        link.write_all(part)?;
        left -= part.len() as u64;
    }
    Ok(())
}
