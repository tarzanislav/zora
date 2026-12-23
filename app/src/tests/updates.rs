//! Nová verzia v okne: kedy sa ZORA pripojiť nesmie a čo sa povie človeku.

use tauri::ipc::Channel;
use zora_core::programs::Day;
use zora_core::release::Architecture;
use zora_core::signed::{Keys, PublicKey};
use zora_update::Memory;

use super::*;
use crate::updates::{Forbidden, Look, look, state, waits};
use net::Net;
use net::toy::{new_key, text};

#[path = "../../../crates/zora-update/tests/parts/net.rs"]
#[allow(dead_code)]
mod net;

/// Okno na vymyslenom počítači a stránka, na ktorej je vydanie 9.0.0.
struct Window {
    bench: Bench,
    net: Net,
    key: PublicKey,
    keys: Keys,
    work: Work,
    forbidden: Forbidden,
}

impl Window {
    fn new(name: &str) -> Self {
        let (key, backup) = (new_key(), new_key());
        let keys = format!("hlavny: {}\nzalozny: {}", text(&key.0), text(&backup.0));
        let window = Self {
            bench: Bench::new(name),
            net: Net::default(),
            key,
            keys: Keys::parse(&keys).unwrap(),
            work: Work::default(),
            forbidden: Forbidden::default(),
        };
        window.release();
        window
    }

    fn release(&self) {
        let own = if cfg!(target_arch = "aarch64") {
            Architecture::Arm64
        } else {
            Architecture::X64
        };
        let processor = if own == Architecture::X64 {
            "x64"
        } else {
            "arm64"
        };
        let list = net::list("9.0.0").replace("x64", processor);
        self.net.publish(&self.key, &list);
    }

    fn look(&self, asked: bool) -> Result<Look, String> {
        let host = self.bench.host();
        look(
            &host,
            &self.work,
            &self.forbidden,
            &self.keys,
            &self.net,
            asked,
        )
    }

    /// Ani samo, ani na žiadosť človeka sa ZORA nepripojí.
    #[track_caller]
    fn stays_offline(&self) {
        assert_eq!(self.look(false).unwrap().news, None);
        let reason = self.look(true).unwrap_err();
        assert!(reason.contains("pracuje"), "{reason}");
        assert_eq!(self.net.asked.take(), [""; 0]);
        assert_eq!(Memory::read(&self.bench.data.0).tried, None);
    }
}

#[test]
fn window_tells_about_the_new_version() {
    let window = Window::new("oznam");
    let look = window.look(false).unwrap();
    assert_eq!(look.news.as_deref(), Some("Je nová verzia 9.0.0."));
    assert!(look.ready);
    assert_eq!(look.checked, Some(Day::today().0));
    assert_eq!(window.net.asked.take().len(), 2);
    // Keď niet čo oznámiť, odpoveď dostane iba ten, kto sa pýtal.
    let running = env!("CARGO_PKG_VERSION");
    let list = net::list(running);
    window.net.publish(&window.key, &list);
    Memory::change(&window.bench.data.0, |memory| memory.seen = None).unwrap();
    let look = window.look(true).unwrap();
    assert_eq!(
        (look.news, look.text.as_str()),
        (None, "Máš najnovšiu verziu.")
    );
}

#[test]
fn failure_disturbs_only_who_asked() {
    let window = Window::new("oznam-chyba");
    window.net.files.take();
    let quiet = window.look(false).unwrap();
    assert_eq!((quiet.news, quiet.checked), (None, None));
    let reason = window.look(true).unwrap_err();
    assert_eq!(reason, "Nová verzia sa nezistila: server neodpovedá.");
}

#[test]
fn working_window_stays_offline() {
    let window = Window::new("oznam-praca");
    let channel = Channel::new(|_| Ok(()));
    let busy = window.work.begin(&channel).unwrap();
    window.stays_offline();
    drop(busy);
    // Posledný beh čaká na reštart.
    *crate::open(&window.work.restart) = true;
    window.stays_offline();
    *crate::open(&window.work.restart) = false;
    assert!(window.look(true).unwrap().ready);
}

#[test]
fn another_working_window_keeps_this_one_offline() {
    let window = Window::new("oznam-ine-okno");
    let lock = crate::run::lock(&window.bench.host()).unwrap();
    window.stays_offline();
    drop(lock);
    assert!(window.look(false).unwrap().ready);
}

/// Čakanie na reštart platí aj po zatvorení okna; okno, ktoré sa otvorí potom, o behu nevie.
#[test]
fn run_waiting_for_a_restart_keeps_every_window_offline() {
    let window = Window::new("oznam-restart");
    let bench = &window.bench;
    let summary = bench.set(bench.session(), &[EXTENSIONS]).unwrap();
    assert_eq!(summary.restart, None);
    assert!(!waits(&bench.data.0));
    let summary = bench.set(bench.session(), &[HELP]).unwrap();
    assert_eq!(summary.restart, Some("Treba reštart"));
    assert!(waits(&bench.data.0));
    window.stays_offline();
    // Reštart sa mimo Windows nespozná, značku zmaže až ten.
    fs::remove_file(bench.data.0.join(crate::run::WAITS)).unwrap();
    assert!(window.look(false).unwrap().ready);
}

#[test]
fn account_and_profile_can_both_forbid_it() {
    let window = Window::new("oznam-zakaz");
    let (forbidden, data) = (&window.forbidden, &window.bench.data.0);
    assert!(forbidden.is_on(data));
    forbidden.follow(Some(false));
    assert!(!forbidden.is_on(data));
    assert_eq!(window.look(false), Ok(Look::default()));
    assert_eq!(window.net.asked.take(), [""; 0]);
    // Profil bez tohto poľa nič nemení.
    forbidden.follow(None);
    assert!(!forbidden.is_on(data));
    forbidden.follow(Some(true));
    assert!(forbidden.is_on(data));
    // Čo zakázalo konto, profil nepovolí.
    Memory::change(data, |memory| memory.on = false).unwrap();
    forbidden.follow(Some(true));
    assert!(!forbidden.is_on(data));
    assert_eq!(window.look(false), Ok(Look::default()));
    assert_eq!(window.net.asked.take(), [""; 0]);
}

#[test]
fn settings_say_why_it_cannot_work() {
    let bench = Bench::new("oznam-stav");
    let elevated = state(Some(&bench.data.0), true);
    assert!(elevated.problem.unwrap().contains("s právami správcu"));
    // Kým vlastník kľúče nenastaví, táto zostava sa nepripojí.
    let unset = zora_core::stamp::embedded_keys()
        .unwrap()
        .as_slice()
        .is_empty();
    let own = state(Some(&bench.data.0), false);
    assert_eq!(own.problem.is_some(), unset);
    assert!(own.on && own.checked.is_none());
}

#[test]
fn profile_carries_the_choice() {
    let bench = Bench::new("oznam-profil");
    let text = r#"{ "format": 3, "nova_verzia": false, "volby": [] }"#;
    fs::write(bench.beside.0.join("Zora.json"), text).unwrap();
    let shelf = crate::profiles::Shelf::Program;
    let opened = crate::profiles::load(&bench.host(), shelf, "Zora", &bench.catalog).unwrap();
    assert_eq!(opened.updates, Some(false));
    assert!(format!("{opened:?}").contains("Novú verziu ZORA podľa profilu nezisťuje."));
}

/// Bez otázok sa nová verzia nezisťuje: tá časť programu o nej ani nevie.
#[test]
fn unattended_run_knows_nothing_about_new_versions() {
    let code = include_str!("../unattended.rs");
    assert!(!code.contains("updates") && !code.contains("zora_update"));
}
