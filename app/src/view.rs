//! Čo okno ukáže. Všetky údaje a texty vznikajú tu, okno ich iba kreslí.
//!
//! Počítač sa tu iba číta: [`inspect`] ho dostane tak, že doň zapísať nemôže. Prácu robí `run`.

use std::borrow::{Borrow, Cow};
use std::collections::HashSet;

use serde::Serialize;
use zora_core::apps::App;
use zora_core::browsers::{Links, today as in_browsers};
use zora_core::catalog::{Catalog, Operation, Scope, Setting};
use zora_core::choice::Choice;
use zora_core::describe::{Difference, Private, Words, takes_effect, technical};
use zora_core::drive::{Field, Form, Letter, free_letters};
use zora_core::names::{Named, before_restart, clash};
use zora_core::plan::{PlanItem, Status, current, plan};
use zora_core::programs::{PREFIX, Program, separate};
use zora_core::record::Change;
use zora_core::startup::find;
use zora_core::state::Place;
use zora_core::system::System;
use zora_helper::access::FolderAccess;
use zora_helper::protocol::{SetReport, SetResult, UndoReport, UndoResult};
use zora_helper::supply::Shop;

use crate::apps::{self, Cleanup};
use crate::programs;

/// O koľko programov po štarte mohlo od otvorenia okna ubudnúť.
const MAX_VANISHED: usize = 100;

/// Všetko, čo okno potrebuje hneď po otvorení, ešte bez stavu počítača.
#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    version: &'static str,
    /// Na čo upozorniť hneď po otvorení.
    warnings: Vec<String>,
    /// Prečo ZORA voľby konta nezmení.
    account_problem: Option<&'static str>,
    /// Čo povedať o minulom spustení, ktoré sa neskončilo normálne. Doplní to `main`.
    pub unfinished: Option<&'static str>,
    /// Či sa píše podrobný denník.
    pub diary: bool,
    /// Či práve beží Dohľad.
    pub watch: bool,
    /// Zisťovanie novej verzie. Doplní ho `main`.
    pub updates: Updates,
    pub groups: Vec<GroupView>,
    /// Dvojice volieb, ktoré sa navzájom vylučujú.
    rivals: Vec<[String; 2]>,
}

/// Zisťovanie novej verzie v Nastaveniach.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Updates {
    /// Prečo sa zisťovať nedá.
    pub problem: Option<&'static str>,
    /// Či ju ZORA zisťuje sama.
    pub on: bool,
    /// Kedy ju naposledy zistila, deň od roku 1970.
    pub checked: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GroupView {
    pub name: String,
    pub settings: Vec<SettingView>,
    /// Či sú to programy; skupina má potom aj tlačidlo na odinštalovanie.
    pub programs: bool,
    /// Text o úrovni upratovania, ak sú to aplikácie; skupina má potom aj tlačidlo na ich vrátenie.
    pub cleanup: Option<&'static str>,
}

/// Voľba a jej popis.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SettingView {
    pub id: String,
    pub name: String,
    pub recommended: bool,
    pub description: String,
    pub side_effect: String,
    /// Na čo treba upozorniť osobitne.
    pub notes: Vec<&'static str>,
    /// Krátke údaje: názov a hodnota.
    pub facts: Vec<(&'static str, String)>,
    /// Presné technické názvy toho, čo voľba mení.
    pub technical: Vec<String>,
    /// Či mení počítač; inak mení iba konto.
    pub computer: bool,
    /// Kedy sa zmena prejaví, ak nie hneď.
    pub takes_effect: Option<&'static str>,
    /// Pole, do ktorého treba niečo napísať.
    pub field: Option<FieldView>,
    /// Príklad cesty, ak voľba pripája sieťový adresár.
    pub drive: Option<String>,
    /// Údaje navyše, ak je to program.
    pub program: Option<programs::ProgramView>,
    /// Pri programe po štarte, či ho ZORA navrhuje vypnúť; inak nič.
    pub suggested: Option<bool>,
    /// Či ju robí Windows sám a môže to trvať aj minúty.
    pub slow: bool,
    /// Či aj jej stav zisťuje Windows dlhšie než ostatné.
    pub late: bool,
    /// Vlastné slová pre niektoré stavy v zozname.
    pub labels: Vec<(Kind, &'static str)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldView {
    label: String,
    hint: String,
    example: String,
    /// Či text patrí iba jednému počítaču, takže do spoločného profilu nepatrí.
    unique: bool,
    /// Čo doň patrí; zoznam odkazov má vlastné polia a stránka ho posiela ako JSON.
    what: Named,
    /// Začiatok, ktorý stránka doplní adrese, keď ho človek nenapísal. V stránke samej žiadna adresa nie je.
    scheme: &'static str,
}

/// Skutočný stav jednej voľby, alebo ako dopadla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub id: String,
    pub kind: Kind,
    /// Stav slovom.
    pub label: &'static str,
    /// Prečo sa voľba netýka počítača, nedá sa zistiť alebo sa nepodarila.
    pub reason: Option<String>,
    /// Čo by sa zmenilo alebo čo sa zmenilo, každá časť zvlášť.
    pub changes: Vec<ChangeView>,
    /// Dnešné hodnoty voľby, ktorá už je nastavená.
    pub values: Vec<(String, String)>,
    /// Prečo sa niektoré časti vynechajú.
    pub left_out: Vec<String>,
    /// Čo ešte treba o výsledku vedieť.
    pub notes: Vec<String>,
    /// Dnešná hodnota, ktorú voľba s textom ukazuje vždy.
    pub today: Option<String>,
    /// Voľné písmená pre sieťový disk; pri iných voľbách prázdne.
    pub letters: Vec<Letter>,
    /// Ktoré pole sieťového disku treba opraviť.
    pub wrong: Option<Field>,
    /// Ktorý odkaz treba opraviť, od nuly.
    pub wrong_link: Option<usize>,
    /// Či inštalátor programu žiada reštart.
    #[serde(skip)]
    pub restart: bool,
}

impl Finding {
    /// Stav bez podrobností.
    pub fn new(id: &str, kind: Kind, label: &'static str, reason: Option<String>) -> Self {
        Self {
            id: id.to_owned(),
            kind,
            label,
            reason,
            changes: Vec::new(),
            values: Vec::new(),
            left_out: Vec::new(),
            notes: Vec::new(),
            today: None,
            letters: Vec::new(),
            wrong: None,
            wrong_link: None,
            restart: false,
        }
    }
}

/// Druh stavu. Podľa neho okno vyberie farbu a či sa voľba dá zaškrtnúť.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Change,
    AlreadySet,
    NotApplicable,
    Unknown,
    /// Pole na text je prázdne.
    Empty,
    /// Text v poli nespĺňa pravidlá.
    Invalid,
    /// Zmenené alebo vrátené.
    Changed,
    /// Vrátiť sa nemá, lebo to medzitým zmenil niekto iný.
    Kept,
    /// V počítači je staršia verzia programu a ZORA ju neprepisuje.
    Older,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeView {
    pub name: String,
    pub from: String,
    pub to: String,
    /// Čo patrí do záznamu pre človeka namiesto hodnôt.
    #[serde(skip)]
    pub private: Option<Private>,
}

impl From<Difference> for ChangeView {
    fn from(part: Difference) -> Self {
        Self {
            name: part.name,
            from: part.from,
            to: part.to,
            private: part.private,
        }
    }
}

/// Pripraví zoznam volieb, programov a aplikácií. `access` hovorí, kto môže meniť súbory v priečinku programu,
/// `account_problem`, prečo ZORA voľby konta nezmení.
pub fn overview(
    catalog: &Catalog,
    programs: &[Program],
    apps: &[App],
    access: &FolderAccess,
    account_problem: Option<&'static str>,
) -> Overview {
    let groups = catalog.groups.iter().map(|group| GroupView {
        name: group.name.clone(),
        settings: catalog
            .settings
            .iter()
            .filter(|setting| setting.group == group.id)
            .map(setting_view)
            .collect(),
        programs: false,
        cleanup: None,
    });
    let others = programs::group(programs).into_iter();
    let others = others.chain(apps::group(apps));
    Overview {
        version: env!("CARGO_PKG_VERSION"),
        warnings: account_problem
            .map(|problem| format!("Voľby konta sa nezmenia: {problem}"))
            .into_iter()
            .chain(warning(access))
            .collect(),
        account_problem,
        unfinished: None,
        diary: true,
        watch: false,
        updates: Updates::default(),
        groups: groups.chain(others).collect(),
        rivals: rivals(&catalog.settings),
    }
}

fn rivals(settings: &[Setting]) -> Vec<[String; 2]> {
    let pairs = settings.iter().flat_map(|setting| {
        let own = move |id: &String| [setting.id.clone(), id.clone()];
        setting.excludes.iter().map(own)
    });
    pairs.collect()
}

pub fn setting_view(setting: &Setting) -> SettingView {
    let takes_effect = takes_effect(setting.restart);
    let computer = setting.scope == Scope::Computer;
    let yes_no = |yes| if yes { "áno" } else { "nie" }.to_owned();
    let mut notes = Vec::new();
    if !setting.documented {
        notes.push("Nezdokumentované: Microsoft toto nastavenie neopisuje.");
    }
    if setting.weakens_security {
        notes.push("Oslabuje bezpečnosť počítača.");
    }
    SettingView {
        id: setting.id.clone(),
        name: setting.name.clone(),
        recommended: setting.recommended,
        description: setting.description.clone(),
        side_effect: setting.side_effect.clone(),
        notes,
        facts: vec![
            ("Prejaví sa", takes_effect.unwrap_or("hneď").to_owned()),
            ("Dá sa vrátiť", yes_no(setting.reversible)),
            ("Práva správcu", yes_no(computer)),
        ],
        technical: setting.operations.iter().filter_map(technical).collect(),
        computer,
        takes_effect,
        field: setting.field().map(|field| FieldView {
            label: field.label.clone(),
            hint: field.hint.clone(),
            example: field.example.clone(),
            unique: field.name == Named::Computer,
            what: field.name,
            scheme: "https://",
        }),
        drive: setting.drive_example().map(ToOwned::to_owned),
        slow: (setting.operations.iter()).any(|own| matches!(own, Operation::Special(_))),
        late: (setting.operations.iter()).any(|own| own.place() == Some(Place::Smb1)),
        ..SettingView::default()
    }
}

fn warning(access: &FolderAccess) -> Option<String> {
    match access {
        FolderAccess::OnlyAdministrators | FolderAccess::ThisAccount => None,
        FolderAccess::Others => Some(
            "Súbor ZORY môžu v tomto priečinku zmeniť aj iné kontá. Istejšie je skopírovať ho \
             do vlastného priečinka, napríklad do Dokumentov, a spustiť odtiaľ."
                .to_owned(),
        ),
        FolderAccess::Unknown(reason) => Some(format!(
            "Nedá sa zistiť, kto môže meniť súbor ZORY v tomto priečinku: {reason}."
        )),
    }
}

/// Zistí skutočný stav volieb v poradí, v akom si ich okno vypýtalo, a posúdi texty v nich.
///
/// Voľby musia byť z katalógu alebo programy po štarte, každá iba raz a text smie mať iba tá, ktorá si
/// ho pýta. `form` sú údaje pre sieťový disk, bez hesla. Inak sa nečíta nič. Programy a aplikácie sú až
/// za voľbami.
pub fn inspect(
    words: Words<'_>,
    shop: &Shop<'_>,
    cleanup: &Cleanup<'_>,
    choices: Vec<Choice>,
    form: Option<&Form>,
) -> Result<Vec<Finding>, String> {
    let wrong = "Okno si vypýtalo neplatný zoznam volieb.";
    let (programs, choices) = separate(shop.programs, choices).map_err(|_| wrong)?;
    let (apps, choices) = zora_core::apps::separate(cleanup.apps, choices).map_err(|_| wrong)?;
    let settings = known(words.catalog, &choices).ok_or(wrong)?;
    let system = words.system;
    let texts = choices.iter().map(|choice| choice.text.as_deref());
    let filled = settings
        .iter()
        .zip(texts)
        .map(|(setting, text)| match (text, form) {
            (Some(_), _) => setting.filled(text).map_err(|problem| (problem, None)),
            (None, Some(form)) if setting.drive_example().is_some() && !form.is_empty() => {
                let drive = form.check(system);
                let drive = drive.map_err(|problem| (problem.text, Some(problem.field)))?;
                Ok(setting.with_drive(&drive))
            }
            _ => Ok(setting.clone().into_owned()),
        });
    let filled: Vec<Result<Setting, _>> = filled.collect();
    let valid: Vec<Setting> = filled.iter().flatten().cloned().collect();
    let findings = settings.iter().zip(filled).map(|(setting, filled)| {
        let (problem, wrong) = match filled {
            Ok(filled) => match clash(system, &filled, &valid) {
                None => return preview(&filled, words),
                Some(problem) => (problem.to_owned(), None),
            },
            Err(problem) => problem,
        };
        let what = setting.field().map(|field| field.name);
        let text = choices.iter().find(|choice| choice.id == setting.id);
        let text = text.and_then(|choice| choice.text.as_deref());
        let links = text.filter(|_| what == Some(Named::Links));
        let label = match what {
            Some(Named::Links) => "Oprav odkazy",
            Some(Named::Homepage) => "Oprav adresu",
            _ if wrong.is_some() => "Oprav údaje",
            _ => "Oprav názov",
        };
        Finding {
            today: today(setting, words),
            letters: letters(setting, system),
            wrong,
            wrong_link: links.and_then(|text| Links::parse(text).err()?.link),
            ..Finding::new(&setting.id, Kind::Invalid, label, Some(problem))
        }
    });
    let programs = programs.into_iter();
    let programs = programs.map(|program| programs::preview(program, shop));
    let apps = apps.into_iter().map(|app| apps::preview(app, cleanup));
    let mut findings = findings.chain(programs).chain(apps).collect();
    spare_point(&settings, &mut findings);
    Ok(findings)
}

/// Bod obnovenia netreba, keď sa pri tomto výbere v počítači nič iné nezmení. `findings` sa začínajú
/// stavom volieb `settings`.
pub fn spare_point(settings: &[impl Borrow<Setting>], findings: &mut Vec<Finding>) {
    let will_change = |(index, finding): (usize, &Finding)| match settings.get(index) {
        Some(setting) => {
            let setting = setting.borrow();
            setting.scope == Scope::Computer
                && !setting.is_restore_point()
                && matches!(finding.kind, Kind::Change | Kind::Unknown)
        }
        None => finding.id.starts_with(PREFIX) && finding.kind == Kind::Change,
    };
    if findings.iter().enumerate().any(will_change) {
        return;
    }
    let points = settings.iter().zip(findings).filter(|(setting, finding)| {
        let setting: &Setting = (*setting).borrow();
        setting.is_restore_point() && finding.kind == Kind::Change
    });
    for (_, finding) in points {
        let reason = Some("v počítači sa pri tomto výbere nič nezmení".to_owned());
        *finding = Finding::new(&finding.id, Kind::AlreadySet, "Netreba", reason);
    }
}

/// Voľné písmená, ak voľba nejaké potrebuje.
fn letters(setting: &Setting, system: &dyn System) -> Vec<Letter> {
    match setting.drive_example() {
        Some(_) => free_letters(system),
        None => Vec::new(),
    }
}

/// Čo by overená voľba zmenila. Iba číta.
pub fn preview(setting: &Setting, words: Words<'_>) -> Finding {
    finding(plan(words.system, [setting]).remove(0), words)
}

/// Nájde voľby, ktoré si okno vypýtalo. Program, ktorý medzitým z počítača zmizol, nie je chyba.
fn known<'a>(catalog: &'a [Setting], choices: &[Choice]) -> Option<Vec<Cow<'a, Setting>>> {
    // Každá voľba raz, programov mohlo ubudnúť. Dlhší zoznam sa ani neprezerá.
    if choices.len() > catalog.len() + MAX_VANISHED {
        return None;
    }
    let mut seen = HashSet::new();
    let find = |Choice { id, text }: &Choice| {
        let setting = find(catalog, id)?;
        let fits = text.is_none() || setting.field().is_some();
        (seen.insert(id.clone()) && fits).then_some(setting)
    };
    choices.iter().map(find).collect()
}

/// Dnešný názov, odkazy alebo stránka pri voľbe s textom, názov aj s tým, ktorý ho po reštarte nahradí.
fn today(setting: &Setting, words: Words<'_>) -> Option<String> {
    let what = setting.field()?.name;
    if what.is_in_browsers() {
        return in_browsers(words.system, what);
    }
    let (place, now) = current(words.system, setting).pop()?;
    let (_, set) = words.values(&place, &now).pop()?;
    Some(match before_restart(words.system, setting) {
        Some(active) => format!("{active}, po reštarte {set}"),
        None => set,
    })
}

/// Čo treba vedieť o názve počítača: komu sa zmení, alebo že ešte platí starý.
fn name_note(setting: &Setting, kind: Kind, words: Words<'_>) -> Option<String> {
    setting
        .field()
        .filter(|field| field.name == Named::Computer)?;
    match kind {
        Kind::Change | Kind::Changed => Some(
            "Po reštarte uvidia počítač pod novým názvom aj ostatné počítače v sieti".to_owned(),
        ),
        Kind::Empty | Kind::AlreadySet => before_restart(words.system, setting).map(|active| {
            format!("Nový názov je už nastavený, počítač však do reštartu beží ako {active}")
        }),
        _ => None,
    }
}

fn finding(item: PlanItem<'_>, words: Words<'_>) -> Finding {
    let setting = item.setting;
    let (kind, label, reason, changes) = match item.status {
        Status::Change(changes) => (Kind::Change, "Treba zmeniť", None, changes),
        Status::AlreadySet if setting.is_blank() => {
            let reason = Some("kým je pole prázdne, nič sa nemení".to_owned());
            (Kind::Empty, "Nezadané", reason, Vec::new())
        }
        Status::AlreadySet => {
            let waits = before_restart(words.system, setting).is_some();
            let label = if waits {
                "Čaká na reštart"
            } else {
                "Už nastavené"
            };
            (Kind::AlreadySet, label, None, Vec::new())
        }
        Status::NotApplicable(reason) => {
            let reason = Some(reason.to_string());
            (Kind::NotApplicable, "Netýka sa", reason, Vec::new())
        }
        Status::Unknown(reason) => (Kind::Unknown, "Nedá sa zistiť", Some(reason), Vec::new()),
    };
    let values = if matches!(kind, Kind::AlreadySet | Kind::Empty) {
        let now = current(words.system, setting);
        let values = now.iter().flat_map(|(place, now)| words.values(place, now));
        values.collect()
    } else {
        Vec::new()
    };
    let changing = setting.drive().filter(|_| kind == Kind::Change);
    let note = changing.and_then(|drive| drive.note().map(ToOwned::to_owned));
    let note = note.or_else(|| name_note(setting, kind, words));
    let remarks = changes
        .iter()
        .filter_map(|change| words.system.remark(&change.place));
    Finding {
        notes: note.into_iter().chain(remarks).collect(),
        changes: views(&changes, words),
        values,
        left_out: item.left_out,
        today: today(setting, words),
        letters: letters(setting, words.system),
        ..Finding::new(&setting.id, kind, label, reason)
    }
}

fn views(changes: &[Change], words: Words<'_>) -> Vec<ChangeView> {
    let parts = changes
        .iter()
        .flat_map(|c| words.differences(&c.place, &c.original, &c.applied));
    parts.map(ChangeView::from).collect()
}

/// Ako dopadlo nastavenie jednej voľby.
pub fn set_finding(result: &SetResult, words: Words<'_>) -> Finding {
    let mut changes = Vec::new();
    let (kind, label, reason) = match &result.report {
        SetReport::Changed(changed) => {
            changes = views(changed, words);
            (Kind::Changed, "Zmenené", None)
        }
        SetReport::AlreadySet => (Kind::AlreadySet, "Už bolo nastavené", None),
        SetReport::NotApplicable(why) => (Kind::NotApplicable, "Netýka sa", Some(why.clone())),
        SetReport::Unknown(why) => (
            Kind::Unknown,
            "Nedá sa zistiť",
            Some(format!("{why}; nič sa nezmenilo")),
        ),
        SetReport::Failed { reason, restored } => {
            let after = if *restored {
                "všetko je ako predtým"
            } else {
                "pôvodný stav skús obnoviť cez „Vrátiť zmeny“"
            };
            let reason = format!("{reason}; {after}");
            (Kind::Failed, "Nepodarilo sa", Some(reason))
        }
        SetReport::Skipped(why) => (Kind::Skipped, "Vynechané", Some(why.clone())),
    };
    let mut catalog = words.catalog.iter();
    let setting = catalog.find(|setting| setting.id == result.setting);
    let note = setting.and_then(|setting| name_note(setting, kind, words));
    Finding {
        changes,
        left_out: result.left_out.clone(),
        notes: note.into_iter().collect(),
        ..Finding::new(&result.setting, kind, label, reason)
    }
}

/// Ako dopadlo vrátenie, alebo keď je `planned`, ako by dopadlo. Miesta jednej voľby sú spolu.
pub fn undo_findings(results: &[UndoResult], words: Words<'_>, planned: bool) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for result in results {
        let change = &result.change;
        let mut back = words.differences(&change.place, &change.applied, &change.original);
        let names: Vec<&str> = back.iter().map(|part| part.name.as_str()).collect();
        let names = names.join(", ");
        let mut changes = Vec::new();
        let mut notes = Vec::new();
        let (kind, label) = match &result.report {
            UndoReport::Restored => {
                changes = back.into_iter().map(ChangeView::from).collect();
                if planned {
                    (Kind::Change, "Vráti sa")
                } else {
                    (Kind::Changed, "Vrátené")
                }
            }
            UndoReport::NotStarted(reason) => {
                // Posledná časť je beh služby, tá sa nevrátila.
                let name = back.pop().map_or(names, |part| part.name);
                notes.push(format!("{name}: nepodarilo sa ju spustiť ({reason})"));
                changes = back.into_iter().map(ChangeView::from).collect();
                (Kind::Failed, "Vrátené čiastočne")
            }
            UndoReport::AlreadyOriginal => {
                // Pri bode obnovenia, ktorý ochranu disku nezmenil, niet čo menovať.
                if !names.is_empty() {
                    notes.push(format!("{names}: pôvodný stav už platí"));
                }
                (Kind::AlreadySet, "Netreba vrátiť")
            }
            UndoReport::ChangedByOther(now) => {
                let parts = words.differences(&change.place, &change.applied, now);
                notes.extend(parts.iter().map(|part| {
                    // Poznámka ide aj do záznamu, súkromná hodnota do nej nepatrí.
                    let to = match part.private {
                        Some(Private::Words(_, to)) => to,
                        _ => part.to.as_str(),
                    };
                    let name = &part.name;
                    format!("{name}: medzitým to niekto zmenil na „{to}“, ZORA to nechá tak")
                }));
                (Kind::Kept, "Ostáva tak")
            }
            UndoReport::Absent(reason) => {
                notes.push(format!("{names}: {reason}"));
                (Kind::NotApplicable, "Nevracia sa")
            }
            UndoReport::Rejected(reason) | UndoReport::Failed(reason) => {
                notes.extend(back.iter().map(|part| {
                    let (name, original) = (&part.name, &part.to);
                    format!("{name}: {reason}; pôvodný stav bol „{original}“")
                }));
                if back.is_empty() {
                    notes.push(reason.clone());
                }
                (
                    Kind::Failed,
                    if planned { "Neisté" } else { "Nepodarilo sa" },
                )
            }
        };
        if change.place == Place::RestorePoint {
            notes.push("vytvorený bod obnovenia ostáva, ZORA body nemaže".to_owned());
        }
        // O voľbe rozhodne jej najhoršia časť, inak tá, ktorá sa vracia.
        let weight = |kind| match kind {
            Kind::Failed => 3,
            Kind::Change | Kind::Changed => 2,
            Kind::Kept => 1,
            _ => 0,
        };
        if let Some(same) = findings.iter_mut().find(|f| f.id == result.setting) {
            same.changes.append(&mut changes);
            same.notes.append(&mut notes);
            if weight(kind) > weight(same.kind) {
                (same.kind, same.label) = (kind, label);
            }
        } else {
            findings.push(Finding {
                changes,
                notes,
                ..Finding::new(&result.setting, kind, label, None)
            });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use zora_core::catalog::{Edition, ServiceStart, embedded};
    use zora_core::drive::Password;
    use zora_core::names::Name;
    use zora_core::restore_point::Protection;
    use zora_core::smb1::{Part, Smb1};
    use zora_core::state::{Place, ServiceState, State, TimeZoneState};
    use zora_core::system::{Reading, SystemError, Windows};

    use super::*;
    use crate::tests::apps::NO_APPS;
    use crate::tests::store::{Server, Store};

    const POINT: &str = "pocitac.bod-obnovenia";
    const SMB1: &str = "pocitac.bez-smb1";
    const ZONE: &str = "pocitac.casove-pasmo";
    const GROUP: &str = "pocitac.skupina";
    const NAME: &str = "pocitac.nazov";
    const POWER: &str = "pocitac.obrazovka-spanok";
    const AUTOPLAY: &str = "pocitac.automaticke-prehravanie";
    const REMOTE_REGISTRY: &str = "pocitac.vzdialeny-register";
    const EXTENSIONS: &str = "konto.pripony-suborov";
    const DRIVE: &str = "konto.sietovy-disk";

    /// Vymyslený počítač: pásmo UTC, Vzdialený register zakázaný, bez napájania a prípony súborov
    /// sa nedajú prečítať.
    struct Example(Edition);

    impl System for Example {
        fn windows(&self) -> Result<Windows, SystemError> {
            Ok(Windows {
                edition: Some(self.0),
                build: 26100,
            })
        }

        fn read(&self, place: &Place) -> Result<Reading, SystemError> {
            let name = |name: &str| Reading::Found(State::Name(Name(name.to_owned())));
            Ok(match place {
                Place::Registry { .. } => Reading::Found(State::Registry(None)),
                Place::Service(_) => Reading::Found(State::Service(ServiceState {
                    start: ServiceStart::Disabled,
                    running: Some(false),
                })),
                Place::TimeZone => Reading::Found(State::TimeZone(TimeZoneState {
                    id: "UTC".to_owned(),
                    automatic_daylight_saving: false,
                })),
                Place::Power { .. } => Reading::Absent("nie sú tu plány napájania".to_owned()),
                Place::SystemParameter(_) => Reading::Found(State::Switch(true)),
                Place::Explorer(_) => return Err(SystemError::Denied),
                Place::Sounds => Reading::Absent("konto nemá zvukové schémy".to_owned()),
                Place::Workgroup => name("WORKGROUP"),
                Place::ComputerName => name("PC-01"),
                Place::StickyKeysShortcut => Reading::Found(State::Switch(true)),
                Place::VolumeLabel => Reading::Found(State::Label("Windows".to_owned())),
                Place::NetworkLogin(_) => Reading::Found(State::NetworkLogin(None)),
                Place::NetworkDrive(_) => Reading::Found(State::NetworkDrive(None)),
                Place::RestorePoint => Reading::Found(State::RestorePoint(Protection {
                    on: false,
                    point: None,
                })),
                Place::Smb1 => Reading::Found(State::Smb1(Smb1([Part::Protocol].into()))),
                Place::BackgroundApp(_) | Place::Startup(_) | Place::InitialPreferences(_) => {
                    Reading::Absent("nie je".to_owned())
                }
            })
        }

        fn time_zone_name(&self, id: &str) -> Option<String> {
            (id == "UTC").then(|| "(UTC) Koordinovaný svetový čas".to_owned())
        }

        fn remark(&self, place: &Place) -> Option<String> {
            (*place == Place::Smb1).then(|| "v denníku je stopa".to_owned())
        }

        /// Nový názov PC-01 čaká na reštart.
        fn active_name(&self) -> Option<Name> {
            Some(Name("STARY".to_owned()))
        }

        fn write(&mut self, _: &Place, _: &State) -> Result<(), SystemError> {
            unreachable!("okno nesmie nič meniť")
        }
    }

    fn look(edition: Edition, ids: &[&str]) -> Result<Vec<Finding>, String> {
        let choices: Vec<_> = ids.iter().map(|id| (*id, None)).collect();
        judge(edition, &choices)
    }

    fn judge(edition: Edition, choices: &[(&str, Option<&str>)]) -> Result<Vec<Finding>, String> {
        let choices = choices.iter().map(|(id, text)| Choice {
            id: (*id).to_owned(),
            text: text.map(ToOwned::to_owned),
        });
        let choices: Vec<_> = choices.collect();
        let (catalog, system) = (embedded().unwrap().settings, &Example(edition));
        let catalog = &catalog;
        let (store, server) = (Store::default(), Server::default());
        let shop = store.shop(&[], &server);
        inspect(Words { catalog, system }, &shop, &NO_APPS, choices, None)
    }

    #[test]
    fn every_setting_is_shown_once_in_its_group() {
        let catalog = embedded().unwrap();
        let view = overview(&catalog, &[], &[], &FolderAccess::ThisAccount, None);
        let shown = view.groups.iter().map(|group| group.settings.len());
        assert_eq!(shown.sum::<usize>(), catalog.settings.len());
        assert_eq!(view.groups[0].name, "Počítač");
        assert_eq!(view.groups[0].settings[0].id, POINT);
        assert_eq!(view.groups[0].settings[1].id, ZONE);
        assert_eq!(view.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(view.rivals, [["pocitac.spanok-v-sieti", POWER]]);
    }

    #[test]
    fn default_choice_comes_from_the_catalog() {
        let mut catalog = embedded().unwrap();
        catalog.settings[1].recommended = false;
        let view = overview(&catalog, &[], &[], &FolderAccess::ThisAccount, None);
        let settings = view.groups.iter().flat_map(|group| &group.settings);
        let left: Vec<_> = settings.filter(|s| !s.recommended).map(|s| &s.id).collect();
        let all = catalog.settings.iter().filter(|s| !s.recommended);
        assert!(left.contains(&&ZONE.to_owned()) && left.len() == all.count());
    }

    #[test]
    fn description_says_what_the_user_should_know() {
        let catalog = embedded().unwrap();
        let view = |id: &str| setting_view(catalog.settings.iter().find(|s| s.id == id).unwrap());
        let help = view("pocitac.pomoc-na-dialku");
        assert_eq!(
            help.facts,
            [
                ("Prejaví sa", "po reštarte počítača".to_owned()),
                ("Dá sa vrátiť", "áno".to_owned()),
                ("Práva správcu", "áno".to_owned()),
            ]
        );
        assert!(help.notes.is_empty() && help.computer);
        assert!(help.technical[0].contains("fAllowToGetHelp"));
        let extensions = view(EXTENSIONS);
        assert_eq!(extensions.facts[0].1, "hneď");
        assert_eq!(extensions.facts[2].1, "nie");
        assert!(!extensions.computer);
        assert_eq!(view(REMOTE_REGISTRY).notes.len(), 1);
    }

    #[test]
    fn only_a_shared_or_unclear_folder_is_pointed_out() {
        assert_eq!(warning(&FolderAccess::OnlyAdministrators), None);
        assert_eq!(warning(&FolderAccess::ThisAccount), None);
        assert!(warning(&FolderAccess::Others).unwrap().contains("iné"));
        let unknown = FolderAccess::Unknown("priečinok je v sieti".to_owned());
        assert!(warning(&unknown).unwrap().contains("v sieti."));
    }

    #[test]
    fn account_that_will_not_be_changed_is_pointed_out() {
        let catalog = embedded().unwrap();
        let ordinary = overview(&catalog, &[], &[], &FolderAccess::ThisAccount, None);
        assert!(ordinary.warnings.is_empty() && ordinary.account_problem.is_none());
        let view = overview(
            &catalog,
            &[],
            &[],
            &FolderAccess::Others,
            Some("Iné konto."),
        );
        assert_eq!(view.warnings[0], "Voľby konta sa nezmenia: Iné konto.");
        assert_eq!(
            (view.warnings.len(), view.account_problem),
            (2, Some("Iné konto."))
        );
    }

    /// Bod sa ponúkne iba s niečím, čo počítač naozaj zmení. Voľba konta to nie je.
    #[test]
    fn point_is_needed_only_with_a_change_in_the_computer() {
        for (others, needed) in [
            (&[][..], false),
            (&[REMOTE_REGISTRY, "konto.bez-reklam"], false),
            (&[REMOTE_REGISTRY, ZONE], true),
        ] {
            let ids = [&[POINT], others].concat();
            let found = look(Edition::Pro, &ids).unwrap().remove(0);
            let expected = if needed { "Treba zmeniť" } else { "Netreba" };
            assert_eq!(found.label, expected, "{others:?}");
            assert_eq!(found.changes.len(), if needed { 2 } else { 0 });
        }
    }

    #[test]
    fn traces_of_the_old_protocol_are_shown_before_it_is_removed() {
        let found = look(Edition::Pro, &[SMB1]).unwrap().remove(0);
        assert_eq!(found.notes, ["v denníku je stopa"]);
        assert_eq!(found.changes[0].to, "vypnutý");
        let catalog = embedded().unwrap();
        let slow = catalog.settings.iter().filter(|s| setting_view(s).slow);
        assert_eq!(slow.map(|s| &*s.id).collect::<Vec<_>>(), [POINT, SMB1]);
    }

    #[test]
    fn state_is_told_with_details_or_a_reason() {
        let ids = [EXTENSIONS, ZONE, POWER, REMOTE_REGISTRY];
        let found = look(Edition::Pro, &ids).unwrap();
        let kinds: Vec<_> = found.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Unknown,
                Kind::Change,
                Kind::NotApplicable,
                Kind::AlreadySet
            ]
        );
        assert_eq!(found[0].reason.as_deref(), Some("Windows prístup odmietol"));
        let changes: Vec<_> = found[1]
            .changes
            .iter()
            .map(|c| (&*c.from, &*c.to))
            .collect();
        assert_eq!(
            changes,
            [
                (
                    "(UTC) Koordinovaný svetový čas",
                    "Central Europe Standard Time"
                ),
                ("vypnuté", "zapnuté")
            ]
        );
        assert!(found[2].reason.as_ref().unwrap().contains("napájania"));
        assert!(found[3].reason.is_none() && found[3].changes.is_empty());
        let service = "služba Vzdialený register";
        let values = [("spúšťanie", "zakázané"), ("beh", "zastavená")];
        let values = values.map(|(part, value)| (format!("{service}, {part}"), value.to_owned()));
        assert_eq!(found[3].values, values);
        assert!(found[1].values.is_empty());

        let help = look(Edition::Pro, &["pocitac.pomoc-na-dialku"]).unwrap();
        let change = &help[0].changes[0];
        assert_eq!(
            [&*change.name, &*change.from, &*change.to],
            ["Pomoc na diaľku", "rozhoduje Windows", "zakázaná"]
        );

        let home = look(Edition::Home, &[AUTOPLAY]).unwrap();
        assert_eq!(home[0].reason.as_deref(), Some("neplatí pre edíciu Home"));
    }

    #[test]
    fn typed_names_are_judged_with_a_reason() {
        let one = |edition, choice| judge(edition, &[choice]).unwrap().remove(0);
        let empty = one(Edition::Pro, (GROUP, None));
        assert_eq!((empty.kind, empty.label), (Kind::Empty, "Nezadané"));
        assert!(empty.reason.unwrap().contains("nič sa nemení"));
        assert_eq!(empty.today.as_deref(), Some("WORKGROUP"));

        for (choice, part) in [
            ((GROUP, Some("")), "prázdny"),
            ((GROUP, Some("MOJA SKUPINA")), "Medzera"),
            ((GROUP, Some("stary")), "rovnako"),
            ((NAME, Some("PC_01")), "„_“"),
        ] {
            let found = one(Edition::Pro, choice);
            assert_eq!(found.kind, Kind::Invalid);
            assert!(found.reason.unwrap().contains(part), "{part}");
            assert!(found.today.is_some() && found.changes.is_empty());
        }
        let both = [(GROUP, Some("PC-02")), (NAME, Some("PC-02")), (ZONE, None)];
        let kinds = judge(Edition::Pro, &both).unwrap().into_iter();
        let kinds: Vec<_> = kinds.map(|found| found.kind).collect();
        assert_eq!(kinds, [Kind::Invalid, Kind::Invalid, Kind::Change]);

        let good = one(Edition::Pro, (GROUP, Some("SKUPINA")));
        let change = &good.changes[0];
        assert_eq!((good.kind, good.notes.len()), (Kind::Change, 0));
        assert_eq!((&*change.from, &*change.to), ("WORKGROUP", "SKUPINA"));
        let renamed = one(Edition::Pro, (NAME, Some("PC-02")));
        assert!(renamed.notes[0].contains("ostatné počítače v sieti"));

        // nastavené, ale ešte neplatí
        let waits = one(Edition::Pro, (NAME, Some("pc-01")));
        assert_eq!(
            (waits.kind, waits.label),
            (Kind::AlreadySet, "Čaká na reštart")
        );
        assert!(waits.notes[0].contains("beží ako STARY"));
        assert_eq!(waits.today.as_deref(), Some("STARY, po reštarte PC-01"));
        let empty = one(Edition::Pro, (NAME, None));
        assert_eq!((empty.kind, empty.notes.len()), (Kind::Empty, 1));
    }

    #[test]
    fn drive_is_judged_by_field() {
        let judge = |path: &str, user: &str, password| {
            let form = Form {
                letter: "Z".to_owned(),
                path: path.to_owned(),
                user: user.to_owned(),
                password,
            };
            let choices = vec![Choice {
                id: DRIVE.to_owned(),
                text: None,
            }];
            let (catalog, system) = (embedded().unwrap().settings, &Example(Edition::Pro));
            let catalog = &catalog;
            let (store, server) = (Store::default(), Server::default());
            let shop = store.shop(&[], &server);
            let words = Words { catalog, system };
            let found = inspect(words, &shop, &NO_APPS, choices, Some(&form));
            found.unwrap().remove(0)
        };
        let (path, missing) = (r"\\server\adresar", Password::Missing);
        let empty = judge("", "", missing);
        assert_eq!((empty.kind, empty.letters.len()), (Kind::Empty, 23));
        for (path, user, password, wrong) in [
            ("", "meno", missing, Field::Path),
            (path, "a*", Password::Typed, Field::User),
            (path, "meno", missing, Field::Password),
        ] {
            let found = judge(path, user, password);
            assert_eq!((found.kind, found.wrong), (Kind::Invalid, Some(wrong)));
            assert!(found.label == "Oprav údaje" && found.reason.is_some());
            assert_eq!(found.letters.len(), 23);
        }
        let good = judge(path, "meno", Password::Typed);
        assert_eq!((good.kind, good.changes.len()), (Kind::Change, 2));
        assert!(good.notes.is_empty());
        let empty = judge(path, "meno", Password::Empty);
        assert!(empty.notes[0].contains("každý v sieti, kto pozná meno"));
        // Bez mena sa nič nezapamätá.
        let own = judge(path, "", missing);
        assert_eq!((own.changes.len(), own.notes.len()), (1, 1));
        // Kým sa disk nevypĺňa, písmená netreba.
        assert!(look(Edition::Pro, &[ZONE]).unwrap()[0].letters.is_empty());
    }

    #[test]
    fn choice_from_the_window_is_checked() {
        assert!(judge(Edition::Pro, &[(ZONE, Some("UTC"))]).is_err());
        assert!(look(Edition::Pro, &[]).unwrap().is_empty());
        for wrong in [
            &["neznama.volba"][..],
            &[ZONE, ZONE],
            &[ZONE, "Pocitac.casove-pasmo"],
            &[ZONE; 1000],
        ] {
            assert!(look(Edition::Pro, wrong).is_err(), "{wrong:?}");
        }
    }
}
