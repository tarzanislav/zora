//! Bod obnovenia na skutočnom Windows 11. Windows Server ho nemá.

use std::time::Instant;

use zora_core::apply::{Applied, Outcome, apply};
use zora_core::catalog::{Scope, embedded};
use zora_core::record::Record;
use zora_core::restore_point::Protection;
use zora_core::revert::{RevertOutcome, revert};
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System};

use super::{found, message, permitted, powershell};
use crate::ThisComputer;
use crate::restore_point::points;

const POINT: &str = "pocitac.bod-obnovenia";

/// Ako je na tom Windows podľa vlastných nástrojov: riadok s týmto názvom.
fn independent() -> impl Fn(&str) -> String {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/ochrana.ps1");
    let text = powershell(&["-File", script]);
    move |name| {
        let mut lines = text.lines().filter_map(|line| line.split_once(" = "));
        let line = lines.find(|(own, _)| *own == name);
        line.expect(name).1.trim().to_owned()
    }
}

fn protection() -> Protection {
    match found(&Place::RestorePoint) {
        State::RestorePoint(protection) => protection,
        other => panic!("{other:?}"),
    }
}

/// Celá cesta tak, ako ju pôjde skrytá časť: ochrana je vypnutá, bod vznikne, druhý v ten istý deň nie
/// a vrátenie ochranu vypne, bod však nechá.
#[test]
#[ignore = "vytvorí bod obnovenia"]
fn point_is_really_new_and_the_protection_goes_back() {
    let _one = permitted();
    if ThisComputer.windows().unwrap().edition.is_none() {
        return;
    }
    let catalog = embedded().unwrap().settings;
    let setting = catalog.iter().find(|s| s.id == POINT).unwrap();
    let run = |record: &mut Record| -> Applied<'_> {
        let (save, quiet) = (&mut |_: &Record| Ok(()), &mut |_: zora_core::Progress<
            '_,
            _,
        >| {});
        apply(
            &mut ThisComputer,
            Scope::Computer,
            &[setting],
            record,
            save,
            quiet,
        )
        .remove(0)
    };
    let mut lines = Vec::new();
    let mut note = |what: &str| {
        let tell = independent();
        let state = [
            "pouzita",
            "interval",
            "zvazky",
            "body",
            "tienove kopie",
            "vssadmin",
            "limit",
        ];
        let state = state.map(|name| format!("{name}: {}", tell(name)));
        lines.push(format!(
            "{what}: ZORA {:?}; {}",
            protection(),
            state.join(", ")
        ));
    };
    note("stroj sám od seba");
    // Na čistom stroji je vypnutá. Skúša sa práve tento prípad.
    powershell(&[
        "-Command",
        "Invoke-CimMethod -Namespace root/default -ClassName SystemRestore -MethodName Disable -Arguments @{ Drive = \"$env:SystemDrive\\\" } | Out-Null",
    ]);
    note("pred");
    let (before, tell) = (points().unwrap(), independent());
    let shadows = |tell: &dyn Fn(&str) -> String| tell("vssadmin").parse::<usize>().unwrap();
    let old_shadows = shadows(&tell);
    assert_eq!(
        protection(),
        Protection {
            on: false,
            point: Some(false)
        }
    );

    let mut record = Record::default();
    let start = Instant::now();
    let first = run(&mut record);
    let time = start.elapsed().as_secs();
    note(&format!("po vytvorení za {time} s, {:?}", first.outcome));
    let tell = independent();
    let after = points().unwrap();

    let start = Instant::now();
    let second = run(&mut Record::default());
    note(&format!(
        "druhý raz za {} ms, {:?} {:?}",
        start.elapsed().as_millis(),
        second.outcome,
        second.left_out
    ));

    // Zakázané politikou.
    let policy = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore";
    powershell(&[
        "-Command",
        &format!(
            "New-Item '{policy}' -Force | Out-Null; Set-ItemProperty '{policy}' DisableSR 1 -Type DWord"
        ),
    ]);
    let forbidden = ThisComputer.read(&Place::RestorePoint);
    let refused = crate::restore_point::write(Protection {
        on: true,
        point: Some(true),
    });
    powershell(&["-Command", &format!("Remove-Item '{policy}' -Recurse")]);
    note(&format!("politika, {forbidden:?}, {refused:?}"));

    let results = revert(
        &mut ThisComputer,
        Scope::Computer,
        &catalog,
        &record,
        &mut |_| {},
    );
    let reverted: Vec<_> = results.into_iter().map(|result| result.outcome).collect();
    note(&format!("po vrátení, {reverted:?}"));
    let last = points().unwrap();

    // Ochrana je zase vypnutá a bod z dneška ostal. Druhý raz ju už Windows sám nezapne.
    let third = run(&mut Record::default());
    let direct = crate::restore_point::write(Protection {
        on: true,
        point: Some(true),
    });
    note(&format!("tretí raz, {:?}, {direct:?}", third.outcome));

    message("notice", "Bod obnovenia", &lines);

    assert_eq!(first.outcome, Outcome::Changed);
    assert_eq!(after.len(), before.len() + 1);
    assert!(tell("body").contains("ZORA"), "{}", tell("body"));
    assert_eq!(shadows(&tell), old_shadows + 1);
    assert_ne!(tell("zvazky"), "");
    assert_eq!(
        (tell("limit"), tell("interval")),
        (String::new(), "1".to_owned())
    );
    assert_eq!(second.outcome, Outcome::AlreadySet);
    assert!(second.left_out[0].contains("mladší ako 24 hodín"));
    assert_eq!(reverted, [RevertOutcome::Restored]);
    assert_eq!(last, after);
    assert!(matches!(forbidden, Ok(Reading::Absent(_))));
    assert!(format!("{refused:?}").contains("politikou"), "{refused:?}");
    assert!(format!("{direct:?}").contains("je vypnutá"), "{direct:?}");
    assert!(
        matches!(&third.outcome, Outcome::NotApplicable(reason) if reason.to_string().contains("je vypnutá"))
    );
}
