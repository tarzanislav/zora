//! Programy v okne: ako sa ukážu, ako dopadne beh a čo z neho ostane v zázname.

use zora_core::catalog::embedded;
use zora_core::programs::Day;
use zora_helper::access::FolderAccess;
use zora_helper::programs::Ended;

use super::apps::NO_APPS;
use super::store::{CHROME, FIRST, NEWEST, SECOND, chrome, content, signed};
use super::*;
use crate::programs::removal;
use crate::run::uninstall;
use crate::view::{Finding, overview};

impl Bench {
    fn look(&self, id: &str) -> Finding {
        let shop = self.host().shop;
        let choices = vec![support::choice(id, None)];
        let found = inspect(self.words(), &shop, &NO_APPS, choices, None);
        found.unwrap().remove(0)
    }

    /// Nastaví voľby aj programy; `stop` sa skúša pri každej správe o priebehu.
    fn install(
        &self,
        settings: &[&str],
        programs: &[&str],
        stop: fn(&Progress) -> bool,
    ) -> Summary {
        self.progress.borrow_mut().clear();
        let settings = settings.iter().map(|id| {
            let mut catalog = self.catalog.iter();
            catalog.find(|setting| setting.id == *id).unwrap()
        });
        let programs = programs.iter().map(|id| {
            let mut programs = self.programs.iter();
            programs.find(|program| program.id == *id).unwrap()
        });
        let (settings, programs): (Vec<_>, Vec<_>) = (settings.collect(), programs.collect());
        let stopped = AtomicBool::new(false);
        let send = |message: Progress| {
            stopped.fetch_or(stop(&message), Ordering::Relaxed);
            self.progress.borrow_mut().push(message);
        };
        let session = self.session();
        set(
            session,
            &settings,
            &programs,
            &[],
            &self.host(),
            &stopped,
            &send,
        )
        .unwrap()
    }
}

#[test]
fn programs_have_their_own_group_and_nothing_is_chosen() {
    let catalog = embedded().unwrap();
    let view = overview(&catalog, &list(), &[], &FolderAccess::ThisAccount, None);
    let group = view.groups.last().unwrap();
    assert!(group.programs && group.name == "Programy" && group.settings.len() == 2);
    assert!(group.settings.iter().all(|view| !view.recommended));
    let facts = &group.settings[0].facts;
    for fact in [
        ("Vydavateľ", "Vydavateľ Prvy"),
        ("Licencia", "MIT"),
        ("Stiahne sa", "0,2 MB"),
    ] {
        assert!(facts.contains(&(fact.0, fact.1.to_owned())), "{facts:?}");
    }
    // Z toho okno spraví nadpisy častí a súčet.
    let sent = serde_json::to_value(&group.settings[1]).unwrap();
    let program = serde_json::json!({ "section": "Nástroje", "size": content(SECOND).len() });
    assert_eq!(sent["program"], program);
    let without = overview(&catalog, &[], &[], &FolderAccess::ThisAccount, None);
    assert!(without.groups.iter().all(|group| !group.programs));
}

#[test]
fn state_of_a_program_says_its_version() {
    let bench = Bench::new("stav");
    let missing = bench.look(FIRST);
    assert_eq!(missing.kind, Kind::Change);
    assert_eq!(
        (&*missing.changes[0].from, &*missing.changes[0].to),
        ("nie je", "26.1")
    );
    for (version, kind, label) in [
        ("26.1", Kind::AlreadySet, "Už v počítači"),
        ("27.0", Kind::AlreadySet, "Novšia verzia"),
        ("25.0", Kind::Older, "Staršia verzia"),
        ("?", Kind::AlreadySet, "Už v počítači"),
    ] {
        bench.store.state().installed.clear();
        bench.store.put("Prvy", version);
        let seen = bench.look(FIRST);
        assert_eq!((seen.kind, seen.label), (kind, label));
        assert!(seen.reason.unwrap().contains(version));
    }
    let day = bench.store.state().today.0;
    bench.store.state().today = Day(day + 61);
    assert!(bench.look(SECOND).notes[1].contains("61 dňami"));
    bench.store.state().today = Day(day + 121);
    let expired = bench.look(SECOND);
    assert_eq!(expired.kind, Kind::NotApplicable);
    assert!(expired.reason.unwrap().contains("novšiu ZORU"));
}

#[test]
fn signed_program_tells_that_nobody_tried_the_file() {
    let mut bench = Bench::new("podpis");
    bench.programs = vec![chrome()];
    bench.store.state().version = Some(String::new());
    let catalog = embedded().unwrap();
    let view = overview(
        &catalog,
        &bench.programs,
        &[],
        &FolderAccess::ThisAccount,
        None,
    );
    let about = &view.groups.last().unwrap().settings[0];
    for part in [
        "najnovšia verzia",
        "vopred nevyskúšala",
        "aktualizuje sám",
        "služb",
        "úloh",
    ] {
        assert!(about.side_effect.contains(part), "{}", about.side_effect);
    }
    let licence = about
        .facts
        .iter()
        .find(|(name, _)| *name == "Licencia")
        .unwrap();
    assert!(
        licence.1.contains("nie je to slobodný softvér"),
        "{licence:?}"
    );
    assert!(
        about
            .technical
            .iter()
            .any(|line| line.contains("podpis Google LLC"))
    );
    assert!(!about.recommended);

    // Pred stiahnutím sa verzia nevie a okno to nezamlčí.
    let missing = bench.look(CHROME);
    assert_eq!(missing.changes[0].to, "najnovšia verzia");
    assert!(missing.notes[0].contains("asi 0,2 MB"), "{missing:?}");
    assert!(
        missing.notes[1].contains("vopred nevyskúšala"),
        "{missing:?}"
    );

    // V priečinku vedľa programu je podvrh, stiahne sa pravý; v súhrne je verzia zo súboru.
    let folder = bench.beside.0.join(zora_helper::supply::BESIDE);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("chrome-x64.msi"), signed(&[(0, "Niekto")])).unwrap();
    let summary = bench.install(&[], &[CHROME], |_| false);
    assert_eq!(summary.title, "Hotovo", "{summary:?}");
    let text = bench.log(&summary);
    for part in [
        "Google Chrome: súbor v priečinku vedľa programu sa nepoužije: súbor podpísal niekto iný",
        "Sťahuje sa Google Chrome, asi 0,2 MB",
        "Google Chrome: podpis súboru je v poriadku, je v ňom verzia 160.0.8200.2",
        "program: nebol → 160.0.8200.2",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // Neskôr sa aktualizuje sám. V okne je jeho dnešná verzia a odinštalovať sa dá.
    assert_eq!(NEWEST, "160.0.8200.2");
    bench.store.state().installed[0].1.version = Some("171.0.9000.2".to_owned());
    let seen = bench.look(CHROME);
    assert_eq!((seen.kind, seen.label), (Kind::AlreadySet, "Už v počítači"));
    assert_eq!(seen.reason.unwrap(), "v počítači je verzia 171.0.9000.2");
    let plan = removal(&bench.host().shop).unwrap();
    assert_eq!(plan.rows[0].changes[0].from, "Google Chrome 171.0.9000.2");
}

#[test]
fn whole_run_downloads_first_and_asks_once() {
    let bench = Bench::new("programy");
    let summary = bench.install(&[HELP], &[FIRST, SECOND], |_| false);
    assert_eq!(summary.title, "Hotovo", "{summary:?}");
    assert_eq!(summary.lines[0], "Počet volieb – zmenené: 3.");
    assert_eq!(bench.asked(), 1);
    let progress = bench.progress.borrow();
    let at = |wanted: &Progress| {
        progress
            .iter()
            .position(|message| message == wanted)
            .unwrap()
    };
    let whole = |id: &str| Progress::Downloading {
        id: id.to_owned(),
        percent: 100,
    };
    // Windows sa opýta, až keď je všetko stiahnuté.
    assert!(at(&whole(FIRST)) < at(&whole(SECOND)) && at(&whole(SECOND)) < at(&Progress::Asking));
    assert!(at(&Progress::Asking) < at(&Progress::Confirming));
    drop(progress);
    let text = bench.log(&summary);
    for part in [
        "Sťahuje sa Prvy 26.1, 0,2 MB",
        "3/3 Druhy 26.1 [program.druhy]",
        "Nainštalovaný",
        "program: nebol → 26.1",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // Druhý raz netreba nič a Windows sa nepýta.
    let summary = bench.install(&[HELP], &[FIRST, SECOND], |_| false);
    assert_eq!((summary.title, bench.asked()), ("Netrebalo zmeniť nič", 0));
}

#[test]
fn stopped_download_leaves_out_only_programs() {
    let bench = Bench::new("zrusene");
    let stop = |message: &Progress| matches!(message, Progress::Downloading { percent, .. } if *percent > 10);
    let summary = bench.install(&[HELP], &[FIRST, SECOND], stop);
    let kinds = kinds(&summary);
    assert_eq!(
        kinds,
        [
            (FIRST, Kind::Skipped),
            (SECOND, Kind::Skipped),
            (HELP, Kind::Changed)
        ]
    );
    assert_eq!(summary.retry, [FIRST, SECOND]);
    assert!(bench.store.state().questions.is_empty());
}

#[test]
fn every_failure_is_told_and_restart_offered() {
    let mut bench = Bench::new("chyby");
    let mut wrong = content(FIRST);
    wrong[0] ^= 1;
    bench.server.sends.insert(FIRST.to_owned(), wrong);
    bench.store.state().ended = Ended::Code(1603);
    let summary = bench.install(&[], &[FIRST, SECOND], |_| false);
    assert_eq!(summary.title, "Nepodarilo sa");
    let reasons: Vec<_> = summary
        .rows
        .iter()
        .map(|row| row.reason.clone().unwrap())
        .collect();
    assert!(
        reasons[0].contains("nie je ten") && reasons[1].contains("1603"),
        "{reasons:?}"
    );

    let summary = bench.install(&[], &[SECOND], |_| false);
    assert_eq!(summary.restart, None);
    // Odmietnuté povolenie je bežný výsledok.
    let programs = [&bench.programs[1]];
    let refused = set(
        bench.refused(),
        &[],
        &programs,
        &[],
        &bench.host(),
        &STOP,
        &|_| {},
    )
    .unwrap();
    assert_eq!(kinds(&refused), [(SECOND, Kind::Skipped)]);
}

#[test]
fn uninstall_is_separate_from_undo() {
    let bench = Bench::new("odinstalovanie");
    let plan = removal(&bench.host().shop).unwrap();
    assert!(plan.confirm.is_none() && plan.lines[0].contains("žiadny program"));
    assert!(uninstall(bench.session(), &bench.host(), &|_| {}).is_err());

    bench.install(&[HELP], &[FIRST, SECOND], |_| false);
    let summary = bench.undo(bench.session());
    assert_eq!(kinds(&summary), [(HELP, Kind::Changed)]);
    assert_eq!(bench.store.state().installed.len(), 2);

    // Jeden program medzitým odinštaloval človek, cudzí v zozname nie je.
    bench
        .store
        .state()
        .installed
        .retain(|(name, _)| name != "Druhy");
    // Kým po ňom v Program Files niečo je, okno povie, čo s tým, a nič samo nezahodí.
    let plan = removal(&bench.host().shop).unwrap();
    let reason = plan.rows[0].reason.clone().unwrap();
    assert!(plan.rows[0].kind == Kind::Unknown && reason.contains("priečinok Druhy"));
    let folder = |folder: &String| folder != "Druhy";
    bench.store.state().folders.retain(folder);
    bench.store.put("Cudzi", "1.0");
    let plan = removal(&bench.host().shop).unwrap();
    let rows: Vec<_> = plan
        .rows
        .iter()
        .map(|row| (row.id.as_str(), row.kind))
        .collect();
    assert_eq!(rows, [(SECOND, Kind::AlreadySet), (FIRST, Kind::Change)]);
    assert!(plan.confirm.is_some());

    let summary = uninstall(bench.session(), &bench.host(), &|_| {}).unwrap();
    assert_eq!(summary.title, "Hotovo");
    assert!(summary.lines[0].starts_with("Počet programov – odinštalované: 1"));
    assert!(summary.retry.is_empty());
    let left = bench.store.state();
    assert!(left.added.is_empty() && left.installed.len() == 1);
    drop(left);
    let text = bench.log(&summary);
    assert!(
        text.contains("odinštalovanie programov, ktoré pridala ZORA"),
        "{text}"
    );
}

#[test]
fn installer_can_ask_for_a_restart() {
    let bench = Bench::new("restart");
    bench.store.state().ended = Ended::Code(3010);
    let summary = bench.install(&[], &[FIRST], |_| false);
    assert_eq!(
        (summary.title, summary.restart),
        ("Hotovo", Some("Treba reštart"))
    );
    assert!(summary.lines[1].contains("až po reštarte"), "{summary:?}");
}

#[test]
fn unattended_run_leaves_programs_out() {
    let bench = Bench::new("bez-otazok");
    let profile = |ids: &[&str]| {
        let ids: Vec<String> = ids
            .iter()
            .map(|id| format!(r#"{{ "id": "{id}" }}"#))
            .collect();
        let text = format!(r#"{{ "format": 1, "volby": [{}] }}"#, ids.join(", "));
        fs::write(bench.beside.0.join("Zora.json"), text).unwrap();
    };
    for elevated in [false, true] {
        profile(&[HELP, FIRST]);
        let args = ["--bez-otazok", "Zora"].map(std::ffi::OsString::from);
        let host = Host {
            data: (!elevated).then(|| bench.data.0.clone()),
            unattended: true,
            ..bench.host()
        };
        let (code, result) = crate::unattended::perform(bench.session(), &host, &args, elevated);
        assert_eq!(code, 2, "{result}");
        assert!(
            result.contains("Programy sa bez otázok neinštalujú"),
            "{result}"
        );
    }
    let state = bench.store.state();
    assert!(state.questions.is_empty() && state.launched.is_empty());
}
