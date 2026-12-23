//! Upratovanie Windows v okne: skupina, náhľad, celé behy a vlastný záznam oddelený od nastavení.

use zora_core::apps::{App, PREFIX};
use zora_core::background::Background;
use zora_core::catalog::embedded;
use zora_helper::access::FolderAccess;

use super::account::{GAME, WEATHER};
use super::*;
use crate::apps::{advice, plan};
use crate::run::restore;
use crate::view::{Finding, overview};

const SOLITAIRE: &str = "aplikacia.solitaire";
const FORECAST: &str = "aplikacia.pocasie";
const NEWS: &str = "aplikacia.spravy";

/// Konto, ktorému ZORA žiadnu aplikáciu neponúka.
pub const NO_APPS: Cleanup<'static> = Cleanup {
    apps: &[],
    packages: &Nothing,
    problem: None,
};

struct Nothing;

impl zora_core::apps::Packages for Nothing {
    fn find(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn is_prepared(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn is_staged(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn is_running(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn register(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

impl Bench {
    fn look_at_apps(&self, ids: &[&str]) -> Vec<Finding> {
        let host = self.host();
        let choices = ids.iter().map(|id| support::choice(id, None)).collect();
        let found = inspect(host.words, &host.shop, &host.cleanup, choices, None);
        found.unwrap()
    }

    fn clean(&self, host: &Host<'_>, settings: &[&str], apps: &[&str]) -> Summary {
        self.progress.borrow_mut().clear();
        let find = |id: &str| {
            self.catalog
                .iter()
                .find(|setting| setting.id == id)
                .unwrap()
        };
        let settings: Vec<&Setting> = settings.iter().map(|id| find(id)).collect();
        let find = |id: &str| self.apps.iter().find(|app| app.id == id).unwrap();
        let apps: Vec<&App> = apps.iter().map(|id| find(id)).collect();
        let send = |message| self.progress.borrow_mut().push(message);
        set(self.session(), &settings, &[], &apps, host, &STOP, &send).unwrap()
    }

    fn planned(&self) -> UndoPlan {
        plan(&self.host().cleanup, &self.data.0).unwrap()
    }

    fn give_back(&self) -> Result<Summary, String> {
        restore(&self.host(), &|_| {})
    }
}

#[test]
fn apps_have_their_own_group_and_nothing_is_chosen() {
    let (catalog, apps) = (embedded().unwrap(), zora_core::apps::embedded().unwrap());
    let view = overview(&catalog, &list(), &apps, &FolderAccess::ThisAccount, None);
    let group = view.groups.last().unwrap();
    assert_eq!(
        (group.name.as_str(), group.programs),
        ("Upratovanie Windows", false)
    );
    let text = group.cleanup.unwrap();
    assert!(text.contains("Lite") && text.contains("Rýchlejší počítač nebude"));
    assert_eq!(group.settings.len(), apps.len());
    for (view, app) in group.settings.iter().zip(&apps) {
        assert!(!view.recommended && !view.computer);
        assert_eq!(
            (&view.side_effect, &view.technical[0]),
            (&app.loses, &app.family)
        );
    }
    assert!(
        view.groups[..view.groups.len() - 1]
            .iter()
            .all(|group| group.cleanup.is_none())
    );
}

#[test]
fn state_says_whether_the_app_can_be_returned() {
    let mut bench = Bench::new("apky-stav");
    let found = bench.look_at_apps(&[SOLITAIRE, NEWS]);
    assert_eq!(
        (found[0].kind, found[0].label),
        (Kind::Change, "Je v konte")
    );
    assert!(found[0].notes[0].contains("aj bez internetu"));
    assert_eq!(
        (found[1].kind, found[1].label),
        (Kind::AlreadySet, "Nie je v konte")
    );
    bench.account.others_only = true;
    let unsure = bench.look_at_apps(&[SOLITAIRE]);
    assert!(unsure[0].notes[0].starts_with("Nie je isté"), "{unsure:?}");
    bench.account.computer.borrow_mut().clear();
    let summary = bench.clean(&bench.host(), &[], &[SOLITAIRE]);
    assert!(summary.rows[0].notes[0].contains("iba Microsoft Store"));
    assert!(
        summary
            .lines
            .iter()
            .all(|line| !line.contains("neuvoľnilo"))
    );
}

#[test]
fn removed_apps_have_their_own_record_and_button() {
    let bench = Bench::new("apky-cele");
    assert!(bench.planned().confirm.is_none() && bench.give_back().is_err());
    let summary = bench.clean(&bench.host(), &[EXTENSIONS], &[SOLITAIRE, FORECAST, NEWS]);
    let report = bench.report(&bench.session(), Ok(Vec::new()), "");
    let removed = format!("odobraté aplikácie: {SOLITAIRE}, {FORECAST}\r\n");
    assert!(report.contains(&removed), "{report}");
    assert_eq!(summary.title, "Hotovo", "{summary:?}");
    assert_eq!(
        summary.lines[0],
        "Počet volieb – zmenené: 3, už bolo nastavené: 1."
    );
    assert!(summary.lines[1].contains("Odobraté aplikácie: 2."));
    assert!(summary.lines[2].contains("Miesto na disku sa tým neuvoľnilo"));
    assert!(bench.account.own.borrow().is_empty());
    let last = bench.progress.borrow().last().cloned();
    assert!(
        matches!(
            last,
            Some(Progress::Done {
                done: 4,
                total: 4,
                ..
            })
        ),
        "{last:?}"
    );
    let log = bench.log(&summary);
    for part in [
        "Solitaire [aplikacia.solitaire]",
        "aplikácia: v konte → odobratá",
    ] {
        assert!(log.contains(part), "{part}: {log}");
    }

    // „Vrátiť zmeny“ o aplikáciách nevie a ony ju nezdržia.
    let undone = bench.undo(bench.session());
    assert_eq!(kinds(&undone), [(EXTENSIONS, Kind::Changed)]);
    assert!(bench.account.own.borrow().is_empty());

    let planned = bench.planned();
    assert_eq!(planned.confirm, Some("Vrátiť aplikácie"));
    assert!(planned.rows.iter().all(|row| row.kind == Kind::Change));
    let summary = bench.give_back().unwrap();
    assert_eq!(
        (summary.title, &*summary.lines[0]),
        ("Hotovo", "Počet aplikácií – vrátené: 2.")
    );
    assert_eq!(*bench.account.own.borrow(), [GAME, WEATHER]);
    assert!(
        bench
            .log(&summary)
            .contains("aplikácia: odobratá → v konte")
    );
    assert!(bench.planned().confirm.is_none());
}

/// Počítač, ktorý beh na pozadí vidí iba pri aplikáciách, čo konto naozaj má.
struct Linked<'a>(Computer, &'a Account);

impl System for Linked<'_> {
    fn windows(&self) -> Result<Windows, SystemError> {
        self.0.windows()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        match place {
            Place::BackgroundApp(family) if !self.1.own.borrow().contains(family) => {
                Ok(Reading::Absent("aplikácia v tomto konte nie je".to_owned()))
            }
            _ => self.0.read(place),
        }
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        self.0.write(place, state)
    }
}

/// Keď sa aplikácia odoberá a zároveň nemá bežať na pozadí, zákaz sa jej už netýka. Ak sa odobrať
/// nedá, platí aspoň ten.
#[test]
fn app_that_goes_away_needs_no_ban_on_the_background() {
    const BACKGROUND: &str = "konto.pozadie-pocasie";
    for running in [false, true] {
        let mut bench = Bench::new("apky-pozadie");
        bench.account.running = running;
        let place = Place::BackgroundApp(WEATHER.to_owned());
        bench
            .computer
            .put(place, State::BackgroundApp(Background(None)));
        let mut session = bench.session();
        session.system = Box::new(Linked(bench.computer.clone(), &bench.account));
        let find = |id: &str| bench.catalog.iter().find(|own| own.id == id).unwrap();
        let app = bench.apps.iter().find(|app| app.id == FORECAST).unwrap();
        let settings = [find(BACKGROUND)];
        let summary = set(
            session,
            &settings,
            &[],
            &[app],
            &bench.host(),
            &STOP,
            &|_| {},
        )
        .unwrap();
        let kind = |id: &str| summary.rows.iter().find(|row| row.id == id).unwrap().kind;
        let expected = if running {
            (Kind::Skipped, Kind::Changed)
        } else {
            (Kind::Changed, Kind::NotApplicable)
        };
        assert_eq!((kind(FORECAST), kind(BACKGROUND)), expected);
        assert_eq!(summary.title == "Hotovo", !running, "{summary:?}");
    }
}

#[test]
fn package_that_vanished_is_told_and_the_rest_returns() {
    let bench = Bench::new("apky-zanikla");
    bench.clean(&bench.host(), &[], &[SOLITAIRE, FORECAST]);
    bench
        .account
        .computer
        .borrow_mut()
        .retain(|own| own != GAME);
    let planned = bench.planned().rows;
    assert_eq!(
        (planned[0].kind, planned[1].kind),
        (Kind::Skipped, Kind::Change)
    );
    assert!(
        planned[0]
            .reason
            .as_ref()
            .unwrap()
            .contains("Microsoft Store")
    );
    let summary = bench.give_back().unwrap();
    assert_eq!(summary.title, "Hotovo iba čiastočne");
    assert!(summary.retry.is_empty());
    assert_eq!(*bench.account.own.borrow(), [WEATHER]);
    assert!(bench.planned().rows.is_empty());

    // Keď už niet čo vrátiť, človek na to vie ZORE povedať, nech zabudne. Samotné odobratie nezaloží
    // záznam o nastaveniach, takže nezakryje skorší beh.
    bench.clean(&bench.host(), &[], &[FORECAST]);
    assert!(bench.session().last().time().is_none());
    bench.account.computer.borrow_mut().clear();
    let planned = bench.planned();
    assert_eq!(planned.confirm, Some("Zabudnúť na ne"));
    assert!(!planned.lines[0].contains("Internet"));
    bench.give_back().unwrap();
    assert!(bench.planned().confirm.is_none());
}

#[test]
fn running_app_and_foreign_account_are_left_out() {
    let mut bench = Bench::new("apky-bezi");
    bench.account.running = true;
    let summary = bench.clean(&bench.host(), &[], &[SOLITAIRE]);
    assert_eq!(kinds(&summary), [(SOLITAIRE, Kind::Skipped)]);
    assert_eq!(summary.retry, [SOLITAIRE]);
    assert!(
        summary.rows[0]
            .reason
            .as_ref()
            .unwrap()
            .contains("zavri ju")
    );
    // Tak ako ostatné voľby konta, keď ZORA beží s právami správcu alebo pod iným kontom.
    bench.account.running = false;
    let mut host = bench.host();
    host.cleanup.problem = Some("Iné konto.");
    let summary = bench.clean(&host, &[], &[SOLITAIRE]);
    assert_eq!(summary.rows[0].reason.as_deref(), Some("Iné konto."));
    assert!(advice(&host.cleanup).is_none());
    assert_eq!(restore(&host, &|_| {}).unwrap_err(), "Iné konto.");
    assert!(bench.account.calls.borrow().is_empty());
}

#[test]
fn suggestion_only_mentions_apps_that_are_there() {
    let bench = Bench::new("apky-navrh");
    let advice = advice(&bench.host().cleanup).unwrap();
    assert!(advice.why.contains("Solitaire, Počasie.") && !advice.why.contains("Clipchamp"));
    let cleanup = bench.host().cleanup;
    let made = suggest(&about(), &bench.catalog, &bench.computer, &cleanup).unwrap();
    let json = serde_json::to_string(&made).unwrap();
    assert!(json.contains("Môžeš upratať Windows") && !json.contains(PREFIX));
    assert!(bench.account.calls.borrow().is_empty());
}

/// Profil aplikáciu iba označí. V okne ju potvrdí človek, bez otázok sa vynechá.
#[test]
fn profile_carries_apps_and_unattended_run_leaves_them_out() {
    let bench = Bench::new("apky-profil");
    let text = format!(
        r#"{{ "format": 1, "volby": [{{ "id": "{EXTENSIONS}" }}, {{ "id": "{SOLITAIRE}" }}] }}"#
    );
    fs::write(bench.beside.0.join("Zora.json"), text).unwrap();
    let host = bench.host();
    let shelf = crate::profiles::Shelf::Program;
    let opened = crate::profiles::load(&host, shelf, "Zora", &bench.catalog).unwrap();
    let opened = format!("{opened:?}");
    assert!(
        opened.contains(SOLITAIRE) && opened.contains("odoberie (1)"),
        "{opened}"
    );
    let args = ["--bez-otazok", "Zora"].map(std::ffi::OsString::from);
    let host = Host {
        unattended: true,
        ..host
    };
    let (code, result) = crate::unattended::perform(bench.session(), &host, &args, false);
    assert_eq!(code, 2, "{result}");
    assert!(
        result.contains("Aplikácie sa bez otázok neodoberajú"),
        "{result}"
    );
    assert!(bench.account.calls.borrow().is_empty());
}
