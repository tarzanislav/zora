//! Šablóny a návrh pre vymyslené počítače: slabý, kancelársky, výkonný, neúplný, Home a hotový.

use std::collections::HashSet;

use zora_core::audit::{Advice, Audit, BY_COMPUTER, Page, Proposal, audit};
use zora_core::catalog::{Edition, Setting, embedded};
use zora_core::choice::conflict;
use zora_core::computer::{Computer, Device, battery_health};
use zora_core::plan::{NotApplicable, PlanItem, Status};
use zora_core::templates::{self, EMBEDDED, Templates, load};

const GB: u64 = 1 << 30;

fn catalog() -> Vec<Setting> {
    embedded().unwrap().settings
}

fn templates() -> Templates {
    templates::embedded(&catalog()).unwrap()
}

/// Bežný stolný počítač, na ktorom všetko funguje.
fn office() -> Computer {
    Computer {
        portable: Some(false),
        cores: Some(4),
        memory: Some(8 * GB),
        solid: Some(true),
        disk: Some((476 * GB, 200 * GB)),
        devices: Some(Vec::new()),
        basic_graphics: Some(false),
        wifi: Some(false),
        smb1_used: Some(false),
        startup: Some(vec!["Vymyslený".to_owned()]),
        restart: Some(false),
        uptime_days: Some(2),
        ..Computer::default()
    }
}

/// Starý notebook, ktorému toho chýba viac.
fn weak() -> Computer {
    Computer {
        portable: Some(true),
        cores: Some(2),
        memory: Some(4 * GB),
        solid: Some(false),
        disk: Some((120 * GB, 8 * GB)),
        battery_health: Some(45),
        devices: Some(vec![Device {
            name: Some("Sieťový radič".to_owned()),
            problem: 28,
        }]),
        wifi: Some(true),
        startup: Some((1..=9).map(|n| format!("Program {n}")).collect()),
        uptime_days: Some(30),
        ..office()
    }
}

fn strong() -> Computer {
    Computer {
        cores: Some(16),
        memory: Some(32 * GB),
        ..office()
    }
}

/// Návrh pre počítač, na ktorom je pri každej voľbe tento stav.
fn suggest(computer: &Computer, status: impl Fn(&Setting) -> Status) -> Audit {
    let catalog = catalog();
    let items = catalog.iter().map(|setting| PlanItem {
        setting,
        // Prázdne pole nemení nič, tak to hlási aj plán.
        status: if setting.is_blank() {
            Status::AlreadySet
        } else {
            status(setting)
        },
        left_out: Vec::new(),
    });
    let audit = audit(computer, &items.collect::<Vec<_>>(), &templates());
    reasonable(&audit, &catalog);
    audit
}

fn nothing_set(computer: &Computer) -> Audit {
    suggest(computer, |_| Status::Change(Vec::new()))
}

/// Čo platí pre každý návrh: každá rada má dôvod, o každej voľbe je povedané práve raz a výber sa dá
/// naozaj nastaviť.
fn reasonable(audit: &Audit, catalog: &[Setting]) {
    let every = |proposal: &Proposal| [proposal.set.clone(), proposal.leave.clone()].concat();
    let all = audit.proposals.iter().flat_map(every);
    for Advice { what, why, .. } in all.chain(audit.advice.clone()) {
        assert!(!what.is_empty() && why.len() > 10, "{what}: {why}");
        assert!(!why.ends_with('.') && !why.starts_with("lebo"), "{why}");
    }
    for proposal in &audit.proposals {
        let told = every(proposal);
        let told = told.iter().flat_map(|advice| advice.what.split(", "));
        let told: Vec<_> = told.filter(|what| *what != "Ovládače nechaj tak").collect();
        let unique: HashSet<_> = told.iter().collect();
        assert_eq!(
            (unique.len(), told.len() + proposal.done),
            (told.len(), catalog.len())
        );
        assert!(
            told.iter()
                .all(|name| catalog.iter().any(|s| s.name == *name))
        );

        let picked = proposal.picks.iter().filter(|(_, take)| *take);
        let picked = picked.map(|(id, _)| catalog.iter().find(|s| s.id == *id).unwrap());
        assert_eq!(conflict(picked), None);
        let blank = catalog.iter().filter(|setting| setting.is_blank());
        assert_eq!(proposal.picks.len() + blank.count(), catalog.len());
    }
}

/// Odporúčaná šablóna.
fn own(audit: &Audit) -> &Proposal {
    let mut own = audit.proposals.iter().filter(|own| own.recommended);
    let first = own.next().expect("odporúčaná šablóna");
    assert!(own.next().is_none());
    first
}

fn takes(proposal: &Proposal, id: &str) -> bool {
    proposal.picks.contains(&(id.to_owned(), true))
}

/// Dôvod pri tejto voľbe.
fn why<'a>(list: &'a [Advice], name: &str) -> &'a str {
    let mut all = list.iter();
    let own = all.find(|advice| advice.what.contains(name));
    &own.unwrap_or_else(|| panic!("{name}: {list:?}")).why
}

fn advice(audit: &Audit) -> Vec<(&str, Option<Page>)> {
    let all = audit.advice.iter();
    all.map(|advice| (advice.what.as_str(), advice.page))
        .collect()
}

#[test]
fn weak_notebook_gets_what_helps_and_what_to_do_alone() {
    let audit = nothing_set(&weak());
    assert_eq!(
        audit.summary,
        "Slabší počítač: 4 GB pamäte, 2 jadrá, pevný disk. Hodí sa naň šablóna „Slabý počítač“."
    );
    let own = own(&audit);
    for id in [
        "konto.bez-animacii",
        "konto.bez-priehladnosti",
        "konto.bez-reklam",
        "pocitac.obrazovka-spanok",
        "pocitac.sluzby-xbox",
    ] {
        assert!(takes(own, id), "{id}");
    }
    // Hotspot sa na notebooku môže hodiť, spánok by prerušil dlhú prácu a vkus patrí človeku.
    for id in [
        "pocitac.sluzby-telefonu",
        "pocitac.spanok-v-sieti",
        "konto.ikony-na-ploche",
        "pocitac.casove-pasmo",
    ] {
        assert!(!takes(own, id), "{id}");
    }
    assert!(why(&own.leave, "hotspot").contains("hodiť"));
    assert!(why(&own.leave, "Ikony na ploche").contains("vkusu"));
    assert_eq!(
        advice(&audit),
        [
            ("Reštartuj počítač", None),
            ("Uvoľni miesto na disku", Some(Page::Storage)),
            (
                "Skontroluj zariadenie: Sieťový radič (bez ovládača)",
                Some(Page::OptionalUpdates)
            ),
            ("Zváž disk SSD", None),
            ("Zváž viac pamäte", None),
            ("Prejdi si programy po štarte", Some(Page::StartupApps)),
            ("Zváž novú batériu", None),
        ]
    );
    let why = |what| why(&audit.advice, what);
    assert!(why("Reštartuj").contains("30 dní"));
    assert!(why("miesto").contains("8 GB"));
    assert!(
        why("po štarte").contains("9 programov): Program 1, ")
            && why("po štarte").contains(" a ďalšie: 1.")
    );
    assert!(why("batériu").contains("45 %"));
}

#[test]
fn office_desktop_keeps_its_looks_and_needs_nothing_more() {
    let audit = nothing_set(&office());
    assert!(audit.summary.ends_with("šablóna „Kancelársky počítač“."));
    let own = own(&audit);
    assert!(takes(own, "pocitac.sluzby-telefonu") && takes(own, "pocitac.veko-tlacidlo"));
    assert!(!takes(own, "konto.bez-animacii") && !takes(own, "pocitac.spanok-v-sieti"));
    assert_eq!(advice(&audit), []);
    assert!(why(&own.leave, "Ovládače nechaj tak").contains("fungujú"));
}

#[test]
fn strong_computer_sleeps_and_keeps_what_games_need() {
    let audit = nothing_set(&strong());
    assert!(audit.summary.ends_with("šablóna „Výkonný počítač“."));
    let desktop = own(&audit);
    assert!(
        takes(desktop, "pocitac.spanok-v-sieti") && !takes(desktop, "pocitac.obrazovka-spanok")
    );
    assert!(!takes(desktop, "pocitac.sluzby-xbox") && !takes(desktop, "pocitac.veko-tlacidlo"));
    assert!(why(&desktop.leave, "služby Xbox").contains("nehráš"));
    let notebook = nothing_set(&Computer {
        portable: Some(true),
        wifi: Some(true),
        ..strong()
    });
    assert!(takes(own(&notebook), "pocitac.veko-tlacidlo"));
}

/// Zariadeniam USB a kartám šetrí iba notebook. Odobrať starý protokol sa navrhne, až keď po ňom nie je
/// ani stopa.
#[test]
fn power_and_the_old_protocol_are_decided_by_the_computer() {
    const USB: &str = "pocitac.usb-bez-uspavania";
    const PCI: &str = "pocitac.pci-bez-uspory";
    const SMB1: &str = "pocitac.bez-smb1";
    let picks = |computer: &Computer| {
        let audit = nothing_set(computer);
        [USB, PCI, SMB1].map(|id| takes(own(&audit), id))
    };
    let used = |smb1_used| Computer {
        smb1_used,
        ..strong()
    };
    let notebook = Computer {
        portable: Some(true),
        ..strong()
    };
    assert_eq!(picks(&office()), [true, false, true]);
    assert_eq!(picks(&strong()), [true, true, true]);
    assert_eq!(picks(&notebook), [false, false, true]);
    assert_eq!(picks(&used(Some(true))), [true, true, false]);
    assert_eq!(picks(&used(None)), [true, true, false]);
    let audit = nothing_set(&used(Some(true)));
    assert!(why(&own(&audit).leave, "SMB 1").contains("môže používať"));
    // Kde už protokol nie je, stopy na iné zariadenia nič neznamenajú.
    let audit = suggest(&used(Some(true)), |_| Status::AlreadySet);
    let leave = own(&audit).leave.iter();
    assert!(leave.clone().all(|advice| !advice.what.contains("SMB 1")));
}

#[test]
fn missing_data_mean_no_recommendation() {
    let nothing = nothing_set(&Computer::default());
    assert!(nothing.proposals.iter().all(|own| !own.recommended));
    assert!(nothing.summary.ends_with("šablónu si preto vyber sám."));
    assert_eq!(advice(&nothing), []);
    for proposal in &nothing.proposals {
        assert!(!takes(proposal, "pocitac.sluzby-telefonu"));
        assert!(
            proposal
                .leave
                .iter()
                .all(|own| !own.what.contains("Ovládače"))
        );
    }
    // Jeden slabý údaj na šablónu stačí, na bežný a výkonný počítač treba všetky tri.
    let half = Computer {
        solid: None,
        ..strong()
    };
    assert!(
        nothing_set(&half)
            .proposals
            .iter()
            .all(|own| !own.recommended)
    );
    let slow = Computer {
        solid: Some(false),
        ..Computer::default()
    };
    assert_eq!(own(&nothing_set(&slow)).name, "Slabý počítač");
    // Čo platí dnes, sa nevie, preto sa to nenavrhne ani nezaškrtne.
    let locked = suggest(&office(), |_| {
        Status::Unknown("Windows prístup odmietol".to_owned())
    });
    for proposal in &locked.proposals {
        assert!(proposal.set.is_empty() && proposal.picks.iter().all(|(_, take)| !take));
    }
    assert!(why(&own(&locked).leave, "Bez reklám").contains("prístup odmietol"));
}

#[test]
fn home_edition_is_told_in_advance() {
    let audit = suggest(&office(), |setting| {
        if setting.editions.contains(&Edition::Home) {
            Status::Change(Vec::new())
        } else {
            Status::NotApplicable(NotApplicable::Edition(Some(Edition::Home)))
        }
    });
    let own = own(&audit);
    assert_eq!(
        why(&own.leave, "Vypnúť Pomoc na diaľku"),
        "edícia Windows Home to nepodporuje"
    );
    assert!(
        own.set
            .iter()
            .all(|advice| !advice.what.contains("reklamného ID"))
    );
    // Vo výbere ostáva, profil sa môže použiť aj na inej edícii.
    assert!(takes(own, "pocitac.pomoc-na-dialku"));
}

#[test]
fn finished_computer_needs_nothing() {
    let audit = suggest(&office(), |_| Status::AlreadySet);
    for proposal in &audit.proposals {
        assert!(
            proposal.set.is_empty() && proposal.done >= 15,
            "{proposal:?}"
        );
    }
    assert!(takes(own(&audit), "konto.bez-reklam"));
}

#[test]
fn rules_hold_exactly_at_their_limits() {
    let has = |computer: &Computer, what: &str| {
        let audit = nothing_set(computer);
        audit.advice.iter().any(|advice| advice.what.contains(what))
    };
    let programs = |n: usize| Some(vec!["x".to_owned(); n]);
    for (computer, what, expected) in [
        (
            Computer {
                disk: Some((GB * 64, 20 * GB)),
                ..office()
            },
            "miesto",
            false,
        ),
        (
            Computer {
                disk: Some((GB * 64, 20 * GB - 1)),
                ..office()
            },
            "miesto",
            true,
        ),
        (
            Computer {
                uptime_days: Some(13),
                ..office()
            },
            "Reštartuj",
            false,
        ),
        (
            Computer {
                uptime_days: Some(14),
                ..office()
            },
            "Reštartuj",
            true,
        ),
        (
            Computer {
                restart: Some(true),
                ..office()
            },
            "Reštartuj",
            true,
        ),
        (
            Computer {
                startup: programs(9),
                ..office()
            },
            "po štarte",
            false,
        ),
        (
            Computer {
                startup: programs(10),
                ..office()
            },
            "po štarte",
            true,
        ),
        (
            Computer {
                startup: programs(5),
                ..weak()
            },
            "po štarte",
            true,
        ),
        (
            Computer {
                startup: programs(4),
                ..weak()
            },
            "po štarte",
            false,
        ),
        (
            Computer {
                basic_graphics: Some(true),
                ..office()
            },
            "grafiky",
            true,
        ),
        (
            Computer {
                battery_health: Some(60),
                ..office()
            },
            "batériu",
            false,
        ),
        (
            Computer {
                battery_health: Some(59),
                ..office()
            },
            "batériu",
            true,
        ),
        (
            Computer {
                memory: Some(4 * GB - 1),
                ..office()
            },
            "pamäte",
            true,
        ),
        (
            Computer {
                memory: Some(6 * GB),
                ..office()
            },
            "pamäte",
            false,
        ),
    ] {
        assert_eq!(has(&computer, what), expected, "{what}: {computer:?}");
    }
    // Základný adaptér znamená, že ovládače v poriadku nie sú.
    let basic = Computer {
        basic_graphics: Some(true),
        ..office()
    };
    assert!(
        own(&nothing_set(&basic))
            .leave
            .iter()
            .all(|own| !own.what.contains("Ovládače"))
    );
}

#[test]
fn broken_template_file_is_refused() {
    let catalog = catalog();
    let (file, good) = EMBEDDED;
    assert!(load(file, good, &catalog).is_ok());
    let extensions = r#"["konto.pripony-suborov"]"#;
    for (from, to, expected) in [
        (r#""format": 1"#, r#""format": 2"#, "verzia formátu"),
        (r#""base""#, r#""zaklad""#, "nedá prečítať"),
        (r#""strong""#, r#""weaker""#, "práve jedna šablóna"),
        (
            r#""name": "Slabý počítač""#,
            r#""name": """#,
            "názov šablóny",
        ),
        (extensions, r#"["konto.pripony"]"#, "v katalógu nie je"),
        (extensions, "[]", "aspoň jednu voľbu"),
        (
            extensions,
            r#"["konto.pripony-suborov", "konto.bez-zvukov"]"#,
            "viackrát",
        ),
        (
            extensions,
            r#"["konto.pripony-suborov", "pocitac.nazov"]"#,
            "viackrát",
        ),
        (r#""konto.bez-zvukov", "#, "", "chýba miesto"),
        (r#", "konto.sietovy-disk"]"#, "]", "chýba miesto"),
        (
            r#""by_computer": ["pocitac.veko-tlacidlo", "#,
            r#""by_computer": ["#,
            "chýba miesto",
        ),
        ("vyrušujú\"", "vyrušujú.\"", "bez bodky"),
        ("vyrušujú\"", "vyrušujú \"", "na kraji medzeru"),
    ] {
        assert!(good.contains(from), "v súbore chýba {from}");
        let text = good.replacen(from, to, 1);
        let problems = load(file, &text, &catalog).unwrap_err();
        let found = problems
            .iter()
            .any(|problem| problem.message.contains(expected));
        assert!(found, "{from} → {to}: {problems:?}");
    }
    // Voľba s textom, protichodné voľby a voľba, o ktorej počítač rozhodnúť nevie.
    let name = good.replacen(r#""pocitac.nazov", "#, "", 1);
    let name = name.replacen(r#""ids": ["#, r#""ids": ["pocitac.nazov", "#, 1);
    assert!(refused(&name, &catalog, "voľba s textom"));
    let leave = r#"{
          "ids": ["pocitac.obrazovka-spanok"],
          "why": "počítač by v sieti nezaspal nikdy"
        },"#;
    let sleep = r#"["pocitac.spanok-v-sieti"],
          "why": "výkonný"#;
    let screen = sleep.replacen('[', r#"["pocitac.obrazovka-spanok", "#, 1);
    assert!(good.contains(leave) && good.contains(sleep));
    let both = good.replacen(leave, "", 1).replacen(sleep, &screen, 1);
    assert!(refused(&both, &catalog, "vylučuje s"));
    let unruled = good.replacen(
        r#""by_computer": ["#,
        r#""by_computer": ["konto.bez-reklam", "#,
        1,
    );
    assert!(refused(&unruled, &catalog, "viackrát"));
}

fn refused(text: &str, catalog: &[Setting], expected: &str) -> bool {
    let problems = load("skuska.json", text, catalog).unwrap_err();
    problems
        .iter()
        .any(|problem| problem.message.contains(expected))
}

#[test]
fn rules_by_computer_match_the_catalog() {
    let catalog = catalog();
    let templates = templates();
    for (id, _) in BY_COMPUTER {
        assert!(catalog.iter().any(|setting| setting.id == *id), "{id}");
        let mut all = templates.templates.iter();
        assert!(
            all.any(|own| own.by_computer.iter().any(|own| own == id)),
            "{id}"
        );
    }
}

#[test]
fn raw_facts_are_read_carefully() {
    for (original, today, expected) in [
        (50_000, 40_000, Some(80)),
        (50_000, 53_000, Some(100)),
        (50_000, 499, Some(0)),
        (0, 40_000, None),
        (50_000, 0, None),
        (u32::MAX, 40_000, None),
        (50_000, u32::MAX, None),
    ] {
        assert_eq!(battery_health(original, today), expected);
    }
}

#[test]
fn needless_programs_are_named_even_when_there_are_few() {
    let catalog = embedded().unwrap().settings;
    let templates = templates::embedded(&catalog).unwrap();
    let advice = |startup: usize, needless: &[&str]| {
        let computer = Computer {
            startup: Some((1..=startup).map(|n| format!("Program {n}")).collect()),
            needless: needless.iter().map(ToString::to_string).collect(),
            ..office()
        };
        let mut advice = audit(&computer, &[], &templates).advice.into_iter();
        advice.find(|own| own.page == Some(Page::StartupApps))
    };
    assert_eq!(advice(2, &[]), None);
    let few = advice(2, &["Program 1"]).unwrap();
    assert_eq!(
        few.why,
        "tieto stačí otvoriť, keď ich potrebuješ: Program 1"
    );
    let many = advice(10, &["Program 3"]).unwrap().why;
    assert!(many.contains("veľa (10 programov): Program 1, "), "{many}");
    assert!(many.ends_with("Navrhujem vypnúť: Program 3"), "{many}");
}
