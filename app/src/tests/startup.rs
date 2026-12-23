//! Programy po štarte: okno, celý beh, vrátenie, profil a podvrhnutá žiadosť.

use zora_core::profile::Theme;
use zora_core::startup::{Item, Mark};

use super::*;
use crate::profiles::{Draft, Saved, Shelf, load, save};
use crate::startup::view;
use crate::unattended::perform;

const MUSIC: &str = "konto.run:Spotify";
const OWN: &str = r"konto.run:Eva\nástroj";
const AUDIO: &str = "pocitac.run:RtkAudUService";
const JAVA: &str = "pocitac.run32:SunJavaUpdateSched";
const SECURITY: &str = "pocitac.run:SecurityHealth";

fn place(id: &str) -> Place {
    Place::Startup(Item::parse(id).unwrap())
}

fn mark(first: Option<u8>) -> State {
    let bytes = first.map(|first| [first, 0, 0, 0, 9, 8, 7, 6, 5, 4, 3, 2]);
    State::Startup(Mark::read(bytes.as_ref().map(<[u8; 12]>::as_slice)).unwrap())
}

/// Presné bajty poznámky; samotné porovnanie si všíma iba význam.
fn bytes(bench: &Bench, id: &str) -> Option<Vec<u8>> {
    match bench.computer.get(&place(id)) {
        Some(State::Startup(mark)) => mark.bytes().map(<[u8]>::to_vec),
        other => panic!("{other:?}"),
    }
}

/// Počítač s piatimi programami. `Program 5` je v Správcovi úloh vypnutý.
fn bench(name: &str) -> Bench {
    let mut bench = Bench::new(name);
    for (id, command, maker, first) in [
        (
            MUSIC,
            r"C:\Users\Public\Spotify\Spotify.exe --minimized",
            "Spotify Ltd",
            None,
        ),
        (OWN, r"C:\Eva\nastroj.exe", "", Some(2)),
        (
            AUDIO,
            r"C:\Windows\System32\RtkAudUService64.exe",
            "Realtek Semiconductor",
            Some(6),
        ),
        (
            JAVA,
            r"C:\Program Files (x86)\Java\jusched.exe",
            "Oracle",
            Some(3),
        ),
        (
            SECURITY,
            r"C:\Windows\System32\SecurityHealthSystray.exe",
            "Microsoft Corporation",
            Some(4),
        ),
    ] {
        let State::Startup(own) = mark(first) else {
            unreachable!()
        };
        bench.computer.put(place(id), State::Startup(own));
        bench.startup.push(StartupProgram {
            item: Item::parse(id).unwrap(),
            on: own.is_on(),
            command: command.to_owned(),
            installed: command.contains("Windows") || command.contains("Program Files"),
            title: None,
            maker: (!maker.is_empty()).then(|| maker.to_owned()),
        });
    }
    bench.catalog = with_programs(&catalog(), &bench.startup);
    bench
}

#[test]
fn window_gets_both_groups_with_advice_first() {
    let bench = bench("start-okno");
    let mut found = bench.host().startup;
    found.strange = 2;
    let json = serde_json::to_value(view(&found)).unwrap();
    let group = |index: usize| {
        let group = &json["groups"][index];
        let settings = group["settings"].as_array().unwrap().iter();
        let ids: Vec<_> = settings.map(|own| own["id"].as_str().unwrap()).collect();
        (group["name"].as_str().unwrap(), ids)
    };
    assert_eq!(group(0), ("Po štarte: konto", vec![MUSIC, OWN]));
    // Vypnutý program je až na konci.
    assert_eq!(
        group(1),
        ("Po štarte: počítač", vec![AUDIO, SECURITY, JAVA])
    );
    let first = &json["groups"][0]["settings"][0];
    assert_eq!(
        (&first["name"], &first["recommended"]),
        (&"Spotify".into(), &false.into())
    );
    assert_eq!(
        (&first["suggested"], &first["computer"]),
        (&true.into(), &false.into())
    );
    assert_eq!(
        first["labels"][0],
        serde_json::json!(["change", "Navrhujem vypnúť"])
    );
    let facts = first["facts"].to_string();
    assert!(facts.contains("Spotify Ltd (tvrdí to súbor)") && facts.contains("Spotify.exe"));
    let notes = json["notes"].to_string();
    assert!(
        notes.contains("zo Store") && notes.contains("názvom: 2"),
        "{notes}"
    );
    let nothing = serde_json::to_value(view(&Found::default())).unwrap();
    assert_eq!(nothing["groups"].as_array().unwrap().len(), 0);
}

#[test]
fn programs_go_off_and_back_in_both_parts_without_names_in_the_log() {
    let bench = bench("start-beh");
    let summary = bench
        .set(bench.session(), &[MUSIC, OWN, AUDIO, JAVA])
        .unwrap();
    assert_eq!(summary.title, "Hotovo");
    assert_eq!(
        kinds(&summary),
        [
            (AUDIO, Kind::Changed),
            (MUSIC, Kind::Changed),
            (OWN, Kind::Changed),
            (JAVA, Kind::AlreadySet),
        ]
    );
    // Nič netreba reštartovať, týka sa to až ďalšieho prihlásenia.
    assert!(summary.restart.is_none());
    let later = "Programy po štarte sa zmenia až pri ďalšom prihlásení.";
    assert_eq!(summary.lines[1..], [later]);
    for id in [MUSIC, OWN, AUDIO] {
        let now = bytes(&bench, id).unwrap();
        assert_eq!((now.len(), &now[..4]), (12, &[3, 0, 0, 0][..]));
    }
    assert_eq!(bytes(&bench, JAVA).unwrap()[..5], [3, 0, 0, 0, 9]);
    let text = bench.log(&summary);
    for part in [
        "Spotify [konto.run:Spotify]",
        r"<konto>\nástroj [konto.run:<konto>\nástroj]",
    ] {
        assert!(text.contains(part), "chýba „{part}“:\n{text}");
    }
    assert!(text.contains("spustenie po prihlásení: zapnuté → vypnuté"));
    assert!(!text.contains(r"C:\"), "{text}");

    // Správca úloh medzitým poznámku prepísal, stále však znamená vypnuté.
    bench.computer.put(place(AUDIO), mark(Some(1)));
    assert_eq!(bench.plan().confirm, Some("Vrátiť zmeny"));
    let undone = bench.undo(bench.session());
    assert_eq!(undone.title, "Hotovo");
    // Vráti sa presne to, čo tam bolo, aj „nič“.
    assert_eq!(bytes(&bench, MUSIC), None);
    assert_eq!(bytes(&bench, OWN).unwrap()[..5], [2, 0, 0, 0, 9]);
    assert_eq!(bytes(&bench, AUDIO).unwrap()[..5], [6, 0, 0, 0, 9]);
}

#[test]
fn vanished_and_reenabled_programs_are_settled() {
    let mut bench = bench("start-zanik");
    bench.set(bench.session(), &[MUSIC, OWN, AUDIO]).unwrap();
    // Jeden človek zapol sám, dva medzitým odinštaloval; v katalógu už ani jeden nie je.
    bench.computer.put(place(MUSIC), mark(Some(2)));
    for id in [OWN, AUDIO] {
        bench.computer.remove(&place(id));
    }
    bench.startup.retain(|own| own.item.to_string() == MUSIC);
    bench.catalog = with_programs(&catalog(), &bench.startup);
    let writes = bench.computer.write_count();
    let plan = bench.plan();
    assert_eq!(plan.confirm, Some("Uzavrieť beh"));
    let undone = bench.undo(bench.session());
    assert_eq!(undone.title, "Nevrátilo sa nič");
    assert_eq!(bench.computer.write_count(), writes);
    assert!(bench.plan().confirm.is_none(), "beh ostal v zázname");
}

#[test]
fn protection_is_shown_but_never_switched_off() {
    let bench = bench("start-ochrana");
    let summary = bench.set(bench.session(), &[SECURITY]).unwrap();
    assert_eq!(kinds(&summary), [(SECURITY, Kind::NotApplicable)]);
    assert_eq!(summary.rows[0].reason.as_deref(), Some("chráni počítač"));
    assert_eq!((bench.asked(), bench.computer.write_count()), (0, 0));
}

#[test]
fn profile_carries_names_and_another_computer_uses_what_it_has() {
    let bench = bench("start-profil");
    let draft = Draft {
        shelf: Shelf::Program,
        name: "Zora".to_owned(),
        look: None,
        theme: Some(Theme::Day),
        choices: [MUSIC, JAVA, EXTENSIONS]
            .map(|id| support::choice(id, None))
            .into(),
        drive: None,
        unique: false,
        replace: false,
    };
    let saved = save(&bench.host(), draft, true, &bench.catalog).unwrap();
    assert_eq!(saved, Saved::Done { notes: Vec::new() });
    let opened = load(&bench.host(), Shelf::Program, "Zora", &bench.catalog).unwrap();
    let opened = format!("{opened:?}");
    assert!(opened.contains(MUSIC) && opened.contains(JAVA) && opened.contains("notes: []"));

    // Na inom počítači hudba nie je.
    let other = super::Bench::new("start-profil-iny");
    let file = fs::read(bench.beside.0.join("Zora.json")).unwrap();
    fs::write(other.beside.0.join("Zora.json"), file).unwrap();
    let opened = load(&other.host(), Shelf::Program, "Zora", &other.catalog).unwrap();
    let opened = format!("{opened:?}");
    assert!(
        !opened.contains("Spotify") && opened.contains("vynechali: 2"),
        "{opened}"
    );
    let run = |bench: &Bench, elevated: bool| {
        let args = ["--bez-otazok".into(), "Zora".into()];
        let host = Host {
            data: (!elevated).then(|| bench.data.0.clone()),
            unattended: true,
            ..bench.host()
        };
        let mut session = bench.session();
        if elevated {
            session.account = Err("beží s právami správcu".to_owned());
        }
        perform(session, &host, &args, elevated)
    };
    let (code, text) = run(&other, false);
    assert_eq!(code, 0, "{text}");
    // Tam, kde program je, sa vypne.
    assert_eq!(run(&bench, false).0, 0);
    assert_eq!(bytes(&bench, MUSIC).unwrap()[0], 3);
    // S právami správcu sa voľby konta vynechajú, aj keď ich program nevidí.
    let (code, text) = run(&other, true);
    assert!(code == 6 && text.contains(MUSIC), "{code} {text}");
}
