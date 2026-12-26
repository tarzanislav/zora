//! Skúšky katalógu na vymyslených príkladoch. Nastavenia nižšie nie sú skutočné voľby ZORY.

use std::collections::HashSet;

use zora_core::catalog::{self, Operation, Problem, Setting, embedded, load};

const TIME_ZONE: &str = r#"{ "time-zone": { "id": "Central Europe Standard Time" } }"#;
const ACCOUNT_REGISTRY: &str = r#"{ "registry": { "label": "vzor", "unset": "nič",
    "states": [{ "data": { "dword": 1 }, "text": "áno" }], "hive": "HKCU",
    "key": "Software\\Microsoft\\Windows\\CurrentVersion\\Priklad",
    "value": "Vzor", "data": { "dword": 1 } } }"#;

const EFFECT: &str = r#"{ "system-parameter": { "effect": "menu-fade", "enabled": false } }"#;
const EXTENSIONS: &str = r#"{ "explorer": { "option": "show-file-extensions", "enabled": true } }"#;

const TEXT: &str =
    r#"{ "text": { "name": "computer", "label": "Vzor", "hint": "Vzor", "example": "PC-01" } }"#;

const GROUPS: &str = r#"[{ "id": "vymyslena", "name": "Vymyslená" }]"#;

/// Správne vymyslené nastavenie; skúšky v ňom menia vždy iba jednu vec.
fn setting(id: &str, scope: &str, operation: &str) -> String {
    let recommended = !operation.contains(TEXT);
    format!(
        r#"{{
        "id": "{id}", "group": "vymyslena", "recommended": {recommended}, "name": "Vymyslené", "description": "Iba na skúšku.",
        "side_effect": "Žiadny.", "restart": "none", "scope": "{scope}",
        "editions": ["pro", "education"], "min_build": 22631,
        "sources": ["https://learn.microsoft.com/en-us/windows/priklad"],
        "documented": true, "reversible": true, "weakens_security": false,
        "operations": [{operation}] }}"#
    )
}

fn file(settings: &[String]) -> String {
    let settings = settings.join(",");
    format!(r#"{{ "format": 1, "groups": {GROUPS}, "settings": [{settings}] }}"#)
}

fn problems(text: &str) -> Vec<Problem> {
    load([("skuska.json", text)]).expect_err("katalóg mal byť odmietnutý")
}

/// Katalóg musí byť odmietnutý práve pre jednu chybu, ktorej text obsahuje `expected`.
#[track_caller]
fn rejected(text: &str, expected: &str) {
    let found = problems(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains(expected), "{found:?}");
}

#[track_caller]
fn rejected_after(from: &str, to: &str, expected: &str) {
    let good = file(&[setting("skuska.prva", "computer", TIME_ZONE)]);
    assert!(good.contains(from), "v príklade chýba {from}");
    rejected(&good.replacen(from, to, 1), expected);
}

fn registry(kind: &str, hive: &str, key: &str) -> String {
    let key = key.replace('\\', r"\\");
    format!(
        r#"{{ "{kind}": {{ "hive": "{hive}", "key": "{key}", "value": "Vzor",
            "data": {{ "dword": 0 }}, "label": "vzor", "unset": "nič",
            "states": [{{ "data": {{ "dword": 0 }}, "text": "nie" }}] }} }}"#
    )
}

fn one(scope: &str, operation: &str) -> String {
    file(&[setting("skuska.prva", scope, operation)])
}

#[test]
fn embedded_catalog_is_valid() {
    let settings = embedded().expect("zabudovaný katalóg").settings;
    let ids: Vec<_> = settings.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "pocitac.bod-obnovenia",
            "pocitac.casove-pasmo",
            "pocitac.nazov-disku",
            "pocitac.skupina",
            "pocitac.nazov",
            "pocitac.bez-smb1",
            "pocitac.obrazovka-spanok",
            "pocitac.spanok-v-sieti",
            "pocitac.veko-tlacidlo",
            "pocitac.wifi-naplno",
            "pocitac.usb-bez-uspavania",
            "pocitac.pci-bez-uspory",
            "pocitac.odkazy",
            "pocitac.domovska-stranka",
            "pocitac.chrome-bez-ponuk",
            "pocitac.firefox-bez-otazok",
            "pocitac.edge-na-pozadi",
            "pocitac.edge-bez-uvodu",
            "pocitac.edge-bez-doplnkov",
            "pocitac.automaticke-prehravanie",
            "pocitac.pomoc-na-dialku",
            "pocitac.vzdialeny-register",
            "pocitac.pady-programov",
            "pocitac.nove-konta",
            "pocitac.nepotrebne-sluzby",
            "pocitac.sluzby-telefonu",
            "pocitac.sluzby-xbox",
            "pocitac.bez-reklamneho-id",
            "pocitac.bez-noviniek-vo-hladani",
            "pocitac.telemetria-na-minimum",
            "pocitac.start-bez-odporucani",
            "pocitac.hladanie-ako-ikona",
            "pocitac.bez-zobrazenia-uloh",
            "pocitac.bez-zvuku-pri-spusteni",
            "konto.sietovy-disk",
            "konto.pripony-suborov",
            "konto.bez-animacii",
            "konto.ikony-na-ploche",
            "konto.moznosti-priecinka",
            "konto.bez-priehladnosti",
            "konto.bez-zvukov",
            "konto.lepkave-klavesy",
            "konto.hladanie-bez-webu",
            "konto.bez-reklam",
            "konto.pozadie-pocasie",
            "konto.pozadie-spravy",
            "konto.pozadie-solitaire",
            "konto.pozadie-clipchamp",
            "konto.pozadie-centrum-pripomienok",
            "konto.pozadie-ziskat-pomoc",
            "konto.pozadie-media-player",
            "konto.pozadie-to-do",
            "konto.pozadie-telefon",
        ]
    );
}

#[test]
fn embedded_settings_are_grouped_and_recommended() {
    let catalog = embedded().unwrap();
    let count = |id: &str| catalog.settings.iter().filter(|s| s.group == id).count();
    let groups: Vec<_> = catalog.groups.iter().map(|g| &*g.name).collect();
    assert_eq!(
        groups,
        [
            "Počítač",
            "Služby",
            "Sieť",
            "Napájanie",
            "Súkromie a reklamy",
            "Štart a panel úloh",
            "Plocha a Prieskumník",
            "Zvuky a klávesnica",
            "Prehliadače",
            "Aplikácie na pozadí",
        ]
    );
    let counts: Vec<_> = catalog.groups.iter().map(|g| count(&g.id)).collect();
    assert_eq!(counts, [8, 3, 4, 6, 5, 3, 5, 3, 7, 9]);
    // Vopred zaškrtnuté je všetko okrem volieb, do ktorých treba niečo napísať, aplikácií na pozadí
    // a týchto.
    let optional: Vec<_> = catalog
        .settings
        .iter()
        .filter(|s| !s.recommended && !s.is_blank() && s.group != "pozadie")
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(
        optional,
        [
            "pocitac.bez-smb1",
            "pocitac.spanok-v-sieti",
            "pocitac.usb-bez-uspavania",
            "pocitac.pci-bez-uspory",
            "pocitac.chrome-bez-ponuk",
            "pocitac.telemetria-na-minimum",
            "konto.bez-priehladnosti"
        ]
    );
    let background = catalog.settings.iter().filter(|s| s.group == "pozadie");
    assert!(background.clone().all(|s| !s.recommended && !s.documented));
}

#[test]
fn background_app_needs_a_family_name_and_an_account() {
    let app = |package: &str| {
        format!(r#"{{ "background-app": {{ "label": "Vzor", "package": "{package}" }} }}"#)
    };
    let good = "Vzor.Aplikacia_8wekyb3d8bbwe";
    assert!(load([("skuska.json", one("account", &app(good)).as_str())]).is_ok());
    rejected(&one("computer", &app(good)), "iba pre konto");
    for bad in [
        "",
        "Vzor.Aplikacia",
        "Vzor.Aplikacia_8wekyb3d8bbw",
        "Vzor.Aplikacia_8WEKYB3D8BBWE",
        r"..\\Run_8wekyb3d8bbwe",
        "Vzor/Aplikacia_8wekyb3d8bbwe",
        "ab_8wekyb3d8bbwe",
        "Žltá.Aplikacia_8wekyb3d8bbwe",
    ] {
        rejected(&one("account", &app(bad)), "rodinné meno");
    }
}

/// Druhý prehliadač dostane text z poľa tej istej voľby, bez neho by nebolo čo zapísať.
#[test]
fn text_for_another_browser_needs_its_field() {
    let field = |name: &str, example: &str| {
        format!(
            r#"{{ "text": {{ "name": "{name}", "label": "Vzor", "hint": "Vzor", "example": "{example}" }} }}"#
        )
    };
    let copy = r#"{ "browser": { "name": "homepage", "browser": "chrome" } }"#;
    let homepage = field("homepage", "https://example.com");
    let both = |first: &str, second: &str| {
        one("computer", &format!("{first}, {second}"))
            .replace(r#""recommended": true"#, r#""recommended": false"#)
    };
    assert!(load([("skuska.json", both(&homepage, copy).as_str())]).is_ok());
    rejected(&one("computer", copy), "nemá vo voľbe svoje pole");
    let links = copy.replace("homepage", "links");
    rejected(&both(&homepage, &links), "nemá vo voľbe svoje pole");
    let volume = copy.replace("homepage", "volume");
    // Názov disku do prehliadača nepatrí ani s vlastným poľom, konto svoje politiky nezapíše.
    for bad in [both(&field("volume", "A"), &volume), one("account", copy)] {
        assert_eq!(problems(&bad).len(), 2);
    }
    let unknown = copy.replace("chrome", "iny");
    rejected(&both(&homepage, &unknown), "unknown variant");
    let wrong = field("homepage", "example.com");
    rejected(&both(&wrong, copy), "príklad neprejde");
}

/// Program po štarte má každý počítač iný; súbor katalógu ho ani opísať nevie.
#[test]
fn startup_program_cannot_be_in_the_catalog() {
    for operation in [
        r#"{ "startup": "pocitac.run:X" }"#,
        r#"{ "startup": { "item": "pocitac.run:X", "guard": null } }"#,
    ] {
        rejected(&one("computer", operation), "unknown variant");
    }
}

#[test]
fn groups_are_checked_across_files() {
    rejected_after(r#""recommended": true,"#, "", "recommended");
    let more = GROUPS.replace(']', r#", { "id": "ina", "name": "Iná" }]"#);
    rejected_after(GROUPS, &more, "je prázdna");
    rejected_after(GROUPS, "[]", "neexistuje");
    rejected_after(r#""name": "Vymyslená""#, r#""name": """#, "názov skupiny");
    let twice = GROUPS.replace(']', r#", { "id": "vymyslena", "name": "Iná" }]"#);
    rejected_after(GROUPS, &twice, "dvakrát");

    // skupina z jedného súboru platí aj v druhom
    let first = one("computer", TIME_ZONE);
    let second = first
        .replace(GROUPS, "[]")
        .replace("skuska.prva", "skuska.druha");
    let both = load([("a.json", first.as_str()), ("b.json", second.as_str())]).unwrap();
    assert_eq!((both.groups.len(), both.settings.len()), (1, 2));
}

/// Človek má vidieť slová, nie technický názov a číslo.
#[test]
fn registry_and_service_need_words_for_people() {
    let policy = registry("policy", "HKLM", r"SOFTWARE\Policies\Microsoft\Priklad");
    let service =
        r#"{ "service": { "label": "vzor", "name": "Vzor", "start": "disabled", "stop": true } }"#;
    let wrong = |operation: &str, from: &str, to: &str, expected: &str| {
        assert!(operation.contains(from), "v príklade chýba {from}");
        rejected(&one("computer", &operation.replacen(from, to, 1)), expected);
    };
    assert!(load([("skuska.json", one("computer", &policy).as_str())]).is_ok());
    wrong(&policy, r#""label": "vzor", "#, "", "missing field `label`");
    wrong(service, r#""label": "vzor", "#, "", "missing field `label`");
    wrong(
        &policy,
        r#""label": "vzor""#,
        r#""label": """#,
        "názov pre človeka",
    );
    wrong(
        service,
        r#""label": "vzor""#,
        r#""label": """#,
        "názov služby pre človeka",
    );
    wrong(&policy, r#""unset": "nič","#, "", "missing field `unset`");
    wrong(
        &policy,
        r#""unset": "nič""#,
        r#""unset": " ""#,
        "chýbajúcej hodnoty",
    );

    let word = r#"{ "data": { "dword": 0 }, "text": "nie" }"#;
    let other = r#"{ "data": { "dword": 1 }, "text": "áno" }"#;
    wrong(&policy, word, other, "údaja, ktorý sa zapisuje");
    wrong(&policy, word, "", "údaja, ktorý sa zapisuje");
    wrong(&policy, r#""text": "nie""#, r#""text": """#, "význam údaja");
    wrong(
        &policy,
        r#""text": "nie""#,
        r#""text": "nič""#,
        "rovnaký význam",
    );
    for (more, expected) in [
        (
            r#"{ "data": { "dword": 0 }, "text": "áno" }"#,
            "rovnaký význam",
        ),
        (
            r#"{ "data": { "dword": 1 }, "text": "nie" }"#,
            "rovnaký význam",
        ),
        (
            r#"{ "data": { "string": "1" }, "text": "áno" }"#,
            "iného typu",
        ),
    ] {
        wrong(&policy, word, &format!("{word}, {more}"), expected);
    }
}

/// Dve voľby s tým istým miestom by sa pri spoločnom výbere navzájom prepisovali. Smú ho mať, iba keď
/// sa vybrať naraz nedajú.
#[test]
fn embedded_settings_share_a_place_only_when_they_exclude_each_other() {
    let settings = embedded().unwrap().settings;
    // Písmeno sieťového disku a server určí až človek.
    let places = |setting: &Setting| -> Vec<String> {
        let places = setting.operations.iter().filter_map(Operation::place);
        places
            .map(|place| format!("{place:?}").to_ascii_lowercase())
            .collect()
    };
    let mut rivals = Vec::new();
    for (index, setting) in settings.iter().enumerate() {
        let own = places(setting);
        assert_eq!(own.iter().collect::<HashSet<_>>().len(), own.len());
        for other in &settings[..index] {
            let shared = places(other).iter().any(|place| own.contains(place));
            assert_eq!(shared, setting.conflicts_with(other), "{}", setting.id);
            if shared {
                rivals.push([other.id.as_str(), setting.id.as_str()]);
            }
        }
    }
    assert_eq!(
        rivals,
        [["pocitac.obrazovka-spanok", "pocitac.spanok-v-sieti"]]
    );
}

#[test]
fn rivals_must_be_declared_and_never_both_recommended() {
    let power = |ac: u32| {
        format!(
            r#"{{ "power": {{ "subgroup": "00000000-0000-0000-0000-000000000001",
                "setting": "00000000-0000-0000-0000-000000000002", "ac": {ac}, "dc": null }} }}"#
        )
    };
    let pair = |second: u32, change: &dyn Fn(String) -> String| {
        let first = setting("skuska.prva", "computer", &power(0));
        let second = setting("skuska.druha", "computer", &power(second));
        file(&[first, change(second)])
    };
    let excludes = |ids: &str| {
        let ids = format!(r#""weakens_security": false, "excludes": [{ids}],"#);
        move |text: String| text.replace(r#""weakens_security": false,"#, &ids)
    };
    let free = |text: String| text.replace(r#""recommended": true"#, r#""recommended": false"#);
    let declared = excludes(r#""skuska.prva""#);

    rejected(&pair(60, &|text| text), "má vylučovať");
    rejected(&pair(60, &declared), "vopred zaškrtnuté");
    let good = pair(60, &|text| free(declared(text)));
    let settings = load([("skuska.json", good.as_str())]).unwrap().settings;
    let [first, second] = &settings[..] else {
        panic!("{settings:?}")
    };
    assert!(first.conflicts_with(second) && second.conflicts_with(first));
    assert!(!first.conflicts_with(first));
    // Rovnaký zápis v dvoch voľbách neprekáža.
    assert!(load([("skuska.json", pair(0, &|text| text).as_str())]).is_ok());
    for wrong in [r#""skuska.druha""#, r#""skuska.ina""#] {
        let wrong = excludes(wrong);
        let text = pair(0, &|text| free(wrong(text)));
        rejected(&text, "v katalógu nie je");
    }
}

#[test]
fn every_operation_kind_is_accepted() {
    let computer = [
        TIME_ZONE.to_owned(),
        registry(
            "registry",
            "HKLM",
            r"SYSTEM\CurrentControlSet\Control\Priklad",
        ),
        registry("policy", "HKLM", r"SOFTWARE\Policies\Microsoft\Priklad"),
        r#"{ "service": { "label": "vzor", "name": "VymyslenaSluzba", "start": "disabled", "stop": true } }"#
            .to_owned(),
        r#"{ "power": { "subgroup": "00000000-0000-0000-0000-000000000001",
            "setting": "00000000-0000-0000-0000-00000000000a", "ac": 0, "dc": null } }"#
            .to_owned(),
        r#"{ "special": "smb1-removal" }"#.to_owned(),
    ];
    let mut settings: Vec<String> = computer
        .iter()
        .enumerate()
        .map(|(i, operation)| setting(&format!("skuska.pocitac-{i}"), "computer", operation))
        .collect();
    for (i, operation) in [ACCOUNT_REGISTRY, EFFECT, EXTENSIONS].iter().enumerate() {
        settings.push(setting(&format!("skuska.konto-{i}"), "account", operation));
    }
    let text = file(&settings);
    assert_eq!(
        load([("skuska.json", text.as_str())])
            .unwrap()
            .settings
            .len(),
        9
    );
}

#[test]
fn unknown_field_is_an_error() {
    rejected_after(r#""restart""#, r#""poznamka": "x", "restart""#, "poznamka");
    rejected_after(
        r#"{ "id": "Central"#,
        r#"{ "x": 1, "id": "Central"#,
        "unknown field",
    );
    rejected_after(r#""format": 1"#, r#""format": 1, "x": 1"#, "unknown field");
}

#[test]
fn missing_field_and_wrong_type_are_errors() {
    rejected_after(r#""reversible": true,"#, "", "reversible");
    rejected_after(
        r#""min_build": 22631"#,
        r#""min_build": "22631""#,
        "invalid type",
    );
    rejected_after(
        r#""side_effect": "Žiadny.""#,
        r#""side_effect": """#,
        "vedľajší účinok",
    );
}

#[test]
fn unknown_operation_is_an_error() {
    rejected(
        &one("computer", r#"{ "command": { "run": "x" } }"#),
        "unknown variant",
    );
    rejected(
        &one("computer", r#"{ "special": "nieco-ine" }"#),
        "unknown variant",
    );
    // Efekt sa dá určiť iba názvom zo zoznamu, nikdy číslom parametra systému.
    for effect in ["\"ui-effects\"", "4159"] {
        let operation = EFFECT.replace("\"menu-fade\"", effect);
        assert_eq!(problems(&one("account", &operation)).len(), 1);
    }
    let option = EXTENSIONS.replace("show-file-extensions", "hide-icons");
    rejected(&one("account", &option), "unknown variant");
}

#[test]
fn text_field_never_carries_a_value() {
    let good = one("computer", TEXT);
    assert!(load([("skuska.json", good.as_str())]).is_ok());
    for (from, to, message) in [
        // hodnotu píše iba človek
        (r#""hint""#, r#""text": "PC-02", "hint""#, "unknown field"),
        ("PC-01", "PC 01", "príklad"),
        (
            r#""name": "computer""#,
            r#""name": "registry""#,
            "unknown variant",
        ),
        (r#""label": "Vzor""#, r#""label": """#, "názov poľa"),
        (
            r#""recommended": false"#,
            r#""recommended": true"#,
            "vopred zaškrtnutá",
        ),
    ] {
        assert!(good.contains(from), "{from}");
        rejected(&good.replace(from, to), message);
    }
    let two = format!("{TEXT}, {TIME_ZONE}");
    rejected(&one("computer", &two), "jedinú operáciu");
}

#[test]
fn unknown_format_is_an_error() {
    rejected_after(r#""format": 1"#, r#""format": 2"#, "verzia formátu");
}

#[test]
fn duplicate_id_is_an_error_even_across_files() {
    let text = one("computer", TIME_ZONE);
    let second = text.replace(GROUPS, "[]");
    let found = load([("a.json", text.as_str()), ("b.json", second.as_str())]).unwrap_err();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, "b.json");
    assert!(found[0].message.contains("a.json"));
}

#[test]
fn bad_ids_are_rejected() {
    for id in [
        "",
        "bezbodky",
        "Velke.pismena",
        "s.diakritikou-á",
        "a.b.c",
        "a.-b",
        "a b.c",
    ] {
        rejected(
            &file(&[setting(id, "computer", TIME_ZONE)]),
            "označenie má mať",
        );
    }
}

#[test]
fn source_must_be_microsoft_over_https() {
    let good = "https://learn.microsoft.com/en-us/windows/priklad";
    for bad in [
        "http://learn.microsoft.com/en-us/windows/priklad",
        "https://learn.microsoft.com",
        "https://learn.microsoft.com/",
        "https://learn.microsoft.com.example.org/a",
        "https://learn.microsoft.com@example.org/a",
        "https://learn.microsoft.com:8443/a",
        "https://www.example.org/learn.microsoft.com/",
        "https://learn.microsoft.com/a b",
        "",
    ] {
        rejected_after(good, bad, "zdroj musí byť");
    }
    let text = one("computer", TIME_ZONE).replace(good, "https://support.microsoft.com/sk-sk/a");
    assert!(load([("skuska.json", text.as_str())]).is_ok());
}

#[test]
fn every_source_is_checked() {
    let good = r#"["https://learn.microsoft.com/en-us/windows/priklad"]"#;
    let first = "https://learn.microsoft.com/a";
    rejected_after(good, "[]", "chýba zdroj");
    rejected_after(good, &format!(r#"["{first}", "{first}"]"#), "dvakrát");
    rejected_after(
        good,
        &format!(r#"["{first}", "https://www.example.org/b"]"#),
        "zdroj musí byť",
    );
}

#[test]
fn two_operations_on_the_same_place_are_rejected() {
    let first = registry("registry", "HKLM", r"SOFTWARE\Policies\Microsoft\Priklad");
    // iný údaj, iný druh aj iná veľkosť písmen, ale to isté miesto
    let second = registry("policy", "HKLM", r"Software\policies\Microsoft\PRIKLAD")
        .replace(r#""dword": 0"#, r#""dword": 1"#);
    rejected(
        &one("computer", &format!("{first}, {second}")),
        "to isté miesto",
    );
}

#[test]
fn service_is_stopped_only_together_with_disabling() {
    let service = r#"{ "service": { "label": "vzor", "name": "Vymyslena", "start": "manual", "stop": true } }"#;
    rejected(&one("computer", service), "zároveň zakáže");
}

#[test]
fn passwords_do_not_belong_to_the_catalog() {
    let operation = registry(
        "registry",
        "HKLM",
        r"SYSTEM\CurrentControlSet\Control\Priklad",
    )
    .replace(r#""Vzor""#, r#""DefaultPassword""#)
    .replace(r#"{ "dword": 0 }"#, r#"{ "string": "" }"#);
    rejected(&one("computer", &operation), "heslo");
}

#[test]
fn windows_editions_and_build_are_checked() {
    rejected_after(r#"["pro", "education"]"#, "[]", "chýba edícia");
    rejected_after(r#"["pro", "education"]"#, r#"["pro", "pro"]"#, "dvakrát");
    rejected_after("22631", "19045", "nie je Windows 11");
    rejected_after("22631", "226310", "nie je Windows 11");
}

#[test]
fn account_never_writes_to_hklm_and_computer_never_to_hkcu() {
    let policy = r"SOFTWARE\Policies\Microsoft\Priklad";
    let ordinary = r"Software\Microsoft\Windows\CurrentVersion\Priklad";
    rejected(
        &one("account", &registry("registry", "HKLM", ordinary)),
        "iba do HKCU",
    );
    for kind in ["registry", "policy"] {
        rejected(
            &one("computer", &registry(kind, "HKCU", policy)),
            "iba do HKLM",
        );
        // Politiky konta zapíše iba správca, a ten do konta nezapisuje.
        rejected(
            &one("account", &registry(kind, "HKCU", policy)),
            "nie je medzi povolenými",
        );
        let other = r"Software\Microsoft\Windows\CurrentVersion\policies\Explorer";
        rejected(
            &one("account", &registry(kind, "HKCU", other)),
            "bežné konto zapísať nesmie",
        );
    }
}

#[test]
fn operations_keep_to_their_scope() {
    for operation in [
        TIME_ZONE,
        r#"{ "service": { "label": "vzor", "name": "Vymyslena", "start": "manual", "stop": false } }"#,
        r#"{ "special": "smb1-removal" }"#,
        TEXT,
    ] {
        rejected(&one("account", operation), "iba pre počítač");
    }
    for operation in [
        EFFECT,
        EXTENSIONS,
        r#"{ "sound-scheme": "none" }"#,
        r#"{ "sticky-keys-shortcut": false }"#,
    ] {
        rejected(&one("computer", operation), "iba pre konto");
    }
}

#[test]
fn registry_keys_outside_the_allowed_ones_are_rejected() {
    for key in [
        r"SOFTWARE\Priklad",
        r"SAM\SAM",
        r"SYSTEM\CurrentControlSet\Services\Vymyslena",
        // zhodný začiatok názvu nestačí, musí sedieť celá časť
        r"SOFTWARE\Policies\MicrosoftPodvrh\Priklad",
        r"Control Panel\Desktop",
    ] {
        rejected(
            &one("computer", &registry("registry", "HKLM", key)),
            "medzi povolenými",
        );
    }
    rejected(
        &one(
            "account",
            &registry("registry", "HKCU", r"SYSTEM\CurrentControlSet\Control"),
        ),
        "medzi povolenými",
    );
}

#[test]
fn malformed_registry_keys_are_rejected() {
    for key in [
        r"SOFTWARE\Policies\Microsoft\",
        r"SOFTWARE\Policies\Microsoft\\Priklad",
        r"SOFTWARE\Policies\Microsoft\a/b",
        r"SOFTWARE\Policies\Microsoft\ medzera",
    ] {
        rejected(
            &one("computer", &registry("registry", "HKLM", key)),
            "nesprávny tvar",
        );
    }
}

#[test]
fn keys_that_start_programs_are_rejected() {
    for key in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        r"software\microsoft\windows\currentversion\runonce",
        r"SYSTEM\CurrentControlSet\Control\Lsa\Priklad",
    ] {
        rejected(
            &one("computer", &registry("registry", "HKLM", key)),
            "zakázaný",
        );
    }
}

#[test]
fn policy_must_live_among_policies() {
    let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Priklad";
    rejected(
        &one("computer", &registry("policy", "HKLM", key)),
        "vyhradenej pre politiky",
    );
}

#[test]
fn webview2_is_protected() {
    for key in [
        r"SOFTWARE\Policies\Microsoft\Edge\WebView2",
        r"SOFTWARE\Policies\Microsoft\EdgeUpdate",
    ] {
        rejected(
            &one("computer", &registry("policy", "HKLM", key)),
            "WebView2",
        );
    }
    for service in ["edgeupdate", "edgeupdatem"] {
        let operation = format!(
            r#"{{ "service": {{ "label": "vzor", "name": "{service}", "start": "disabled", "stop": true }} }}"#
        );
        rejected(&one("computer", &operation), "WebView2");
    }
}

#[test]
fn power_needs_guids_and_a_value() {
    let power = |subgroup: &str, ac: &str| {
        format!(
            r#"{{ "power": {{ "subgroup": "{subgroup}",
                "setting": "00000000-0000-0000-0000-000000000002", "ac": {ac}, "dc": null }} }}"#
        )
    };
    let guid = "00000000-0000-0000-0000-000000000001";
    rejected(&one("computer", &power("SUB_SLEEP", "0")), "GUID");
    rejected(&one("computer", &power(guid, "null")), "žiadnu hodnotu");
}

#[test]
fn bad_service_and_time_zone_names_are_rejected() {
    let service =
        r#"{ "service": { "label": "vzor", "name": "a b", "start": "manual", "stop": false } }"#;
    rejected(&one("computer", service), "názov služby");
    let zone = r#"{ "time-zone": { "id": "x & y" } }"#;
    rejected(&one("computer", zone), "časového pásma");
}

#[test]
fn all_problems_are_reported_at_once() {
    let bad = one("computer", TIME_ZONE)
        .replace("22631", "1")
        .replace("https://learn", "http://learn");
    assert_eq!(problems(&bad).len(), 2);
}

#[test]
fn empty_catalog_file_is_an_error() {
    rejected(
        r#"{ "format": 1, "groups": [], "settings": [] }"#,
        "žiadne nastavenie",
    );
    assert_eq!(catalog::FORMAT, 1);
}
