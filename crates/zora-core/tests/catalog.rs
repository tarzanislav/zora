//! Skúšky katalógu na vymyslených príkladoch. Nastavenia nižšie nie sú skutočné voľby ZORY.

use std::collections::HashSet;

use zora_core::catalog::{self, Problem, embedded, load};

const TIME_ZONE: &str = r#"{ "time-zone": { "id": "Central Europe Standard Time" } }"#;
const ACCOUNT_REGISTRY: &str = r#"{ "registry": { "hive": "HKCU",
    "key": "Software\\Microsoft\\Windows\\CurrentVersion\\Priklad",
    "value": "Vzor", "data": { "dword": 1 } } }"#;

const EFFECT: &str = r#"{ "system-parameter": { "effect": "menu-fade", "enabled": false } }"#;
const EXTENSIONS: &str = r#"{ "explorer": { "option": "show-file-extensions", "enabled": true } }"#;

/// Správne vymyslené nastavenie; skúšky v ňom menia vždy iba jednu vec.
fn setting(id: &str, scope: &str, operation: &str) -> String {
    format!(
        r#"{{
        "id": "{id}", "name": "Vymyslené", "description": "Iba na skúšku.",
        "side_effect": "Žiadny.", "restart": "none", "scope": "{scope}",
        "editions": ["pro", "education"], "min_build": 22631,
        "sources": ["https://learn.microsoft.com/en-us/windows/priklad"],
        "documented": true, "reversible": true, "weakens_security": false,
        "operations": [{operation}] }}"#
    )
}

fn file(settings: &[String]) -> String {
    format!(r#"{{ "format": 1, "settings": [{}] }}"#, settings.join(","))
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
            "data": {{ "dword": 0 }} }} }}"#
    )
}

fn one(scope: &str, operation: &str) -> String {
    file(&[setting("skuska.prva", scope, operation)])
}

#[test]
fn embedded_catalog_is_valid() {
    let settings = embedded().expect("zabudovaný katalóg");
    let ids: Vec<_> = settings.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "konto.pripony-suborov",
            "konto.bez-animacii",
            "pocitac.casove-pasmo",
            "pocitac.obrazovka-spanok",
            "pocitac.veko-tlacidlo",
            "pocitac.edge-na-pozadi",
            "pocitac.automaticke-prehravanie",
            "pocitac.pomoc-na-dialku",
            "pocitac.vzdialeny-register",
        ]
    );
}

/// Dve voľby s tým istým miestom by sa pri spoločnom výbere navzájom prepisovali.
#[test]
fn embedded_settings_do_not_share_a_place() {
    let settings = embedded().unwrap();
    let places: Vec<String> = settings
        .iter()
        .flat_map(|s| &s.operations)
        .map(|o| format!("{:?}", o.place()).to_ascii_lowercase())
        .collect();
    let unique: HashSet<_> = places.iter().collect();
    assert_eq!(unique.len(), places.len());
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
        r#"{ "service": { "name": "VymyslenaSluzba", "start": "disabled", "stop": true } }"#
            .to_owned(),
        r#"{ "power": { "subgroup": "00000000-0000-0000-0000-000000000001",
            "setting": "00000000-0000-0000-0000-00000000000a", "ac": 0, "dc": null } }"#
            .to_owned(),
        r#"{ "special": "workgroup" }"#.to_owned(),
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
    assert_eq!(load([("skuska.json", text.as_str())]).unwrap().len(), 9);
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
fn unknown_format_is_an_error() {
    rejected_after(r#""format": 1"#, r#""format": 2"#, "verzia formátu");
}

#[test]
fn duplicate_id_is_an_error_even_across_files() {
    let text = one("computer", TIME_ZONE);
    let found = load([("a.json", text.as_str()), ("b.json", text.as_str())]).unwrap_err();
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
    let service = r#"{ "service": { "name": "Vymyslena", "start": "manual", "stop": true } }"#;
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
    for kind in ["registry", "policy"] {
        rejected(
            &one("account", &registry(kind, "HKLM", policy)),
            "iba do HKCU",
        );
        rejected(
            &one("computer", &registry(kind, "HKCU", policy)),
            "iba do HKLM",
        );
    }
}

#[test]
fn operations_keep_to_their_scope() {
    for operation in [
        TIME_ZONE,
        r#"{ "service": { "name": "Vymyslena", "start": "manual", "stop": false } }"#,
        r#"{ "special": "computer-name" }"#,
    ] {
        rejected(&one("account", operation), "iba pre počítač");
    }
    for operation in [EFFECT, EXTENSIONS] {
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
            r#"{{ "service": {{ "name": "{service}", "start": "disabled", "stop": true }} }}"#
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
    let service = r#"{ "service": { "name": "a b", "start": "manual", "stop": false } }"#;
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
    rejected(r#"{ "format": 1, "settings": [] }"#, "žiadne nastavenie");
    assert_eq!(catalog::FORMAT, 1);
}
