//! Programy po štarte: poznámka Windows, čo sa z príkazu spúšťa a čo s programom.

use zora_core::startup::{Item, Mark, Program, Source, Verdict, expand, find, shortcut};

fn program(id: &str, command: &str) -> Program {
    Program {
        item: Item::parse(id).unwrap(),
        on: true,
        command: command.to_owned(),
        installed: command.contains(r"C:\Program Files") || command.contains(r"C:\Windows\"),
        title: None,
        maker: None,
    }
}

fn mark(first: u8) -> Mark {
    let mut bytes = [0; 12];
    bytes[0] = first;
    Mark::read(Some(&bytes)).unwrap()
}

/// Všetky bajty, ktoré na Windows 11 zapísali Nastavenia, Správca úloh a Zabezpečenie Windows.
#[test]
fn odd_first_byte_means_off_and_nothing_else_matters() {
    let on = Mark::read(None).unwrap();
    assert!(on.is_on() && on.bytes().is_none());
    for first in [0, 2, 4, 6] {
        assert!(mark(first).is_on() && mark(first) == on, "{first}");
    }
    for first in [1, 3, 5, 7] {
        assert!(!mark(first).is_on() && mark(first) == mark(3), "{first}");
        assert_ne!(mark(first), on);
    }
    // Čas vypnutia ani zvyšok význam nemení.
    let later = Mark::read(Some(&[2, 9, 9, 9, 1, 2, 3, 4, 5, 6, 7, 8])).unwrap();
    assert_eq!(later, on);
    // Iný tvar ZORA nepozná, takú položku nemení.
    for wrong in [&[][..], &[3], &[3; 11], &[2; 13]] {
        assert!(Mark::read(Some(wrong)).is_none(), "{wrong:?}");
    }
}

#[test]
fn item_keeps_its_name_and_refuses_a_misleading_one() {
    for id in [
        "konto.run:Spotify",
        "konto.priecinok:Odkaz.lnk",
        "pocitac.run:a:b",
        r"pocitac.run32:..\..\Run",
        "pocitac.priecinok:Žltý kôň.lnk",
        r#"konto.run:"C:\x" /y %z%"#,
    ] {
        let item = Item::parse(id).unwrap();
        assert_eq!(item.to_string(), id);
        let json = serde_json::to_string(&item).unwrap();
        assert_eq!(serde_json::from_str::<Item>(&json).unwrap(), item);
        assert_eq!(find(&[], id).unwrap().id, id);
    }
    let long = "ž".repeat(255);
    assert_eq!(Item::new(Source::Computer, &long).unwrap().name(), long);
    // Znak mimo základnej roviny sú v registri dve jednotky.
    let wide = "𝄞".repeat(128);
    for name in [
        "",
        " ",
        " a",
        "a ",
        "a\0b",
        "a\nb",
        "a\u{202e}b",
        "a\u{200b}",
        "\u{feff}a",
        "a\u{fffd}",
        &format!("{long}x"),
        &wide,
    ] {
        assert!(Item::new(Source::Account, name).is_none(), "{name:?}");
        assert!(Item::parse(&format!("konto.run:{name}")).is_none());
    }
    for id in [
        "Spotify",
        "konto.run",
        "konto.runonce:X",
        "KONTO.RUN:X",
        ":X",
        "HKCU:X",
    ] {
        assert!(Item::parse(id).is_none() && find(&[], id).is_none(), "{id}");
        assert!(serde_json::from_value::<Item>(id.into()).is_err());
    }
}

#[test]
fn file_is_found_in_every_shape_of_a_command() {
    let file = |command: &str| program("konto.run:X", command).file();
    for (command, expected) in [
        (r#""C:\A B\c.exe" -x "y z""#, r"C:\A B\c.exe"),
        (r"C:\A B\c.exe /min", r"C:\A B\c.exe"),
        (r"C:\A.exe.d\c.EXE", r"C:\A.exe.d\c.EXE"),
        (r"C:\a\skript.bat 1", r"C:\a\skript.bat"),
        (r#""C:\bez konca"#, r"C:\bez konca"),
        ("  program.exe  ", "program.exe"),
        ("Žľ.exe Ž", "Žľ.exe"),
        (r#"rundll32.exe "C:\a b\c.dll",Start x"#, r"C:\a b\c.dll"),
        (
            r"C:\Windows\system32\rundll32.exe C:\a\c.dll,Start",
            r"C:\a\c.dll",
        ),
        ("rundll32.exe", "rundll32.exe"),
        (
            r"C:\D\Update.exe --processStart Discord.exe",
            r"C:\D\Update.exe",
        ),
        ("", ""),
        (r#""""#, ""),
    ] {
        assert_eq!(file(command), expected, "{command}");
    }
}

#[test]
fn variables_are_replaced_only_when_known() {
    let known = |name: &str| (name == "windir").then(|| r"C:\Windows".to_owned());
    for (text, expected) in [
        (r"%windir%\a.exe", r"C:\Windows\a.exe"),
        (r"%nic%\a.exe %windir%", r"%nic%\a.exe C:\Windows"),
        ("100 % %windir%", r"100 % C:\Windows"),
        ("%", "%"),
        ("%%", "%%"),
        ("", ""),
    ] {
        assert_eq!(expand(text, known), expected);
    }
}

/// Odkaz podľa dokumentu MS-SHLLINK s jednou cestou v dvoch častiach.
fn link(wide: bool, base: &str, rest: &str) -> Vec<u8> {
    let text = |text: &str| -> Vec<u8> {
        if wide {
            let units = text.encode_utf16().chain([0]);
            units.flat_map(u16::to_le_bytes).collect()
        } else {
            text.bytes().chain([0]).collect()
        }
    };
    let header = if wide { 0x24_u32 } else { 0x1C };
    let (base, rest) = (text(base), text(rest));
    let offsets = [header, header + base.len() as u32];
    let mut info = vec![header + (base.len() + rest.len()) as u32, header, 1, 0];
    if wide {
        info.extend([0, 0, 0, offsets[0], offsets[1]]);
    } else {
        info.extend([offsets[0], 0, offsets[1]]);
    }
    let mut file = vec![0; 0x4C];
    file[0] = 0x4C;
    file[20] = 3;
    // Zoznam označení dlhý päť bajtov.
    file.extend([5, 0, 1, 2, 3, 4, 5]);
    file.extend(info.into_iter().flat_map(u32::to_le_bytes));
    file.extend(base);
    file.extend(rest);
    file
}

#[test]
fn shortcut_leads_to_its_target_and_broken_one_nowhere() {
    let path = r"C:\Program Files\Žltý\a.exe";
    assert_eq!(shortcut(&link(true, path, "")).as_deref(), Some(path));
    let two = shortcut(&link(true, r"C:\Žltý\", "a.exe"));
    assert_eq!(two.as_deref(), Some(r"C:\Žltý\a.exe"));
    let plain = link(false, r"C:\a\b.exe", "");
    assert_eq!(shortcut(&plain).as_deref(), Some(r"C:\a\b.exe"));
    // V kódovaní počítača sa diakritika spoľahlivo prečítať nedá.
    assert_eq!(shortcut(&link(false, r"C:\ž.exe", "")), None);
    for end in 0..plain.len() {
        assert_eq!(shortcut(&plain[..end]), None, "{end}");
    }
    // Zlé dĺžky, miesta ani príznaky nesmú viesť za koniec súboru.
    let good = link(true, path, "");
    for at in 0..good.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut bad = good.clone();
            bad[at] = value;
            let _ = shortcut(&bad);
        }
    }
}

#[test]
fn known_programs_get_advice_and_doubt_means_no_advice() {
    use Verdict::{Disable, Guarded, Keep, Undecided};
    for (id, command, verdict) in [
        // Ochrana počítača podľa názvu, súboru aj priečinka.
        (
            r"pocitac.run:SecurityHealth",
            r"C:\Windows\system32\SecurityHealthSystray.exe",
            Guarded,
        ),
        (
            "pocitac.run:Iné",
            r"C:\Windows\system32\securityhealthsystray.exe",
            Guarded,
        ),
        ("pocitac.run:SecurityHealth", "", Guarded),
        (
            "pocitac.run:egui",
            r#""C:\Program Files\ESET\ESET Security\ecmds.exe" /run"#,
            Guarded,
        ),
        (
            "pocitac.run32:X",
            r"C:\Program Files (x86)\Kaspersky Lab\avp.exe",
            Guarded,
        ),
        ("pocitac.priecinok:Malwarebytes.lnk", "", Guarded),
        // V konte sa za ochranu môže iba vydávať.
        (
            "konto.run:SecurityHealth",
            r"C:\Users\Public\SecurityHealthSystray.exe",
            Undecided,
        ),
        // Zariadenia, správa na diaľku a kópie súborov.
        (
            "pocitac.run:Zvuk",
            r"C:\Program Files\Realtek\Audio\RtkNGUI64.exe -s",
            Keep,
        ),
        (
            "pocitac.run:RtkAudUService",
            r"C:\Windows\System32\RtkAudUService64.exe",
            Keep,
        ),
        (
            "pocitac.run:X",
            r"C:\Program Files\Synaptics\SynTP\SynTPEnh.exe",
            Keep,
        ),
        (
            "pocitac.run:HP Software Update",
            r"C:\Program Files (x86)\HP\hpwuschd2.exe",
            Keep,
        ),
        (
            "pocitac.run:DWAgentMon",
            r"C:\Program Files\DWAgent\native\dwaglnc.exe systray",
            Keep,
        ),
        (
            "konto.run:Dropbox",
            r"C:\Program Files (x86)\Dropbox\Client\Dropbox.exe",
            Keep,
        ),
        (
            "konto.run:OneDriveSetup",
            r"C:\Windows\System32\OneDriveSetup.exe /thfirstsetup",
            Keep,
        ),
        // Ten istý názov na mieste, kam zapíše ktokoľvek, dôveru nedostane.
        (
            "konto.run:Realtek",
            r"C:\Users\Public\AppData\Realtek\audio.exe",
            Undecided,
        ),
        // Zbytočné.
        (
            "konto.run:MicrosoftEdgeAutoLaunch_5",
            r#""C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe" --no-startup-window"#,
            Disable,
        ),
        (
            "konto.run:Spotify",
            r"C:\Users\Public\AppData\Roaming\Spotify\Spotify.exe --autostart",
            Disable,
        ),
        (
            "konto.run:Steam",
            r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#,
            Disable,
        ),
        (
            "konto.run:Discord",
            r"C:\Users\Public\AppData\Local\Discord\Update.exe --processStart Discord.exe",
            Disable,
        ),
        (
            "konto.run:Teams",
            r#"C:\x\Teams\Update.exe --processStart "Teams.exe" --a"#,
            Disable,
        ),
        (
            "pocitac.run32:SunJavaUpdateSched",
            r"C:\Program Files (x86)\Java\jusched.exe",
            Disable,
        ),
        (
            "konto.run:X",
            r"C:\Users\Public\Program\AppUpdater.exe",
            Disable,
        ),
        // Rozhodne človek.
        (
            "konto.run:OneDrive",
            r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#,
            Undecided,
        ),
        (
            "konto.run:X",
            r"C:\x\Chat\Update.exe --processStart Chat.exe",
            Undecided,
        ),
        ("konto.run:X", "powershell -w hidden -enc AAAA", Undecided),
        (
            "konto.run:X",
            r"C:\Windows\System32\cmd.exe /c start C:\x\msedge.exe",
            Undecided,
        ),
        ("konto.run:X", "", Undecided),
        (
            "konto.run:Avgnost",
            r"C:\Program Files\Avgnost\a.exe",
            Undecided,
        ),
        (
            "pocitac.run:Avgnost",
            r"C:\Program Files\Avgnost\a.exe",
            Undecided,
        ),
    ] {
        let program = program(id, command);
        let (found, why) = program.verdict();
        assert_eq!(found, verdict, "{id} {command}: {why}");
        assert!(!why.is_empty() && !why.ends_with('.') && !why.starts_with("lebo"));
        let setting = program.setting();
        assert_eq!(setting.id, id);
        assert!(!setting.recommended && setting.reversible && !setting.documented);
        let everyone = setting.side_effect.contains("všetky kontá");
        let expected = id.starts_with("pocitac.") && verdict != Guarded;
        assert_eq!(everyone, expected, "{}", setting.side_effect);
    }
    // Vydavateľ z údajov súboru rozhoduje rovnako ako priečinok, sám však nestačí.
    let mut maker = program("pocitac.run:X", r"C:\Program Files\X\x.exe");
    maker.maker = Some("Realtek Semiconductor".to_owned());
    assert_eq!(maker.verdict().0, Keep);
    maker.installed = false;
    assert_eq!(maker.verdict().0, Undecided);
    maker.maker = Some("Bitdefender".to_owned());
    assert_eq!(maker.verdict().0, Guarded);
}

#[test]
fn name_for_people_never_hides_a_tool_of_windows() {
    let mut own = program("konto.priecinok:Môj odkaz.lnk", r"C:\a\b.exe");
    assert_eq!(own.name(), "Môj odkaz");
    let mut security = program(
        "pocitac.run:SecurityHealth",
        r"C:\Windows\system32\SecurityHealthSystray.exe",
    );
    security.title = Some("Windows Security notification icon".to_owned());
    assert_eq!(security.name(), "Zabezpečenie Windows");
    security.installed = false;
    assert_ne!(security.name(), "Zabezpečenie Windows");
    own.title = Some("Program B".to_owned());
    assert_eq!(own.name(), "Program B");
    for command in [
        "powershell.exe -enc AAAA",
        "powershell -enc AAAA",
        r#""C:\Windows\System32\CMD" /c x"#,
        "mshta http://x",
    ] {
        own.command = command.to_owned();
        assert_eq!(own.name(), "Môj odkaz", "{command}");
        assert!(own.verdict().1.contains("nástroj Windows"), "{command}");
    }
}
