//! Číslo verzie, ktoré vyzerá ako adresa IPv4, napríklad v názve súboru od vydavateľa.
//!
//! Výnimka platí jedine v zozname programov, v ceste adresy na stiahnutie a v názve medzi
//! nainštalovanými, a iba pre číslo, ktoré sa začína rovnako ako verzia toho istého programu. Server,
//! súkromná adresa ani iné číslo cez ňu neprejdú.

use std::net::Ipv4Addr;

use zora_core::programs::{EMBEDDED, Program, load};

/// Zoznam programov, v ktorom sú známe čísla verzií nahradené krížikmi. Stĺpce ostávajú rovnaké. Iný
/// súbor alebo zoznam s chybou sa vráti bez zmeny, takže sa v ňom nájde všetko.
pub fn hide(path: &str, text: String) -> String {
    if path != EMBEDDED.0 {
        return text;
    }
    let Ok(list) = load(path, &text) else {
        return text;
    };
    let mut lines: Vec<String> = text.split('\n').map(ToOwned::to_owned).collect();
    for program in &list.programs {
        let server = program.address().map_or("", |(server, _)| server);
        for (field, before, value) in [
            ("\"url\": ", format!("https://{server}"), &program.url),
            ("\"installed\": {", String::new(), &program.installed.name),
        ] {
            let start = format!("\"{before}");
            let hidden = hide_in(value.strip_prefix(&before).unwrap_or_default(), program);
            let (from, to) = (format!("\"{value}\""), format!("{start}{hidden}\""));
            for line in &mut lines {
                if line.trim_start().starts_with(field) {
                    *line = line.replacen(&from, &to, 1);
                }
            }
        }
    }
    lines.join("\n")
}

/// Nahradí v texte čísla, ktoré patria verzii tohto programu.
fn hide_in(text: &str, program: &Program) -> String {
    let mut done = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let number = &rest[start..];
        let end = number.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (number, after) = number.split_at(end.unwrap_or(number.len()));
        done.push_str(&rest[..start]);
        if is_version(number.trim_end_matches('.'), &program.version) {
            done.extend(number.chars().map(|c| if c == '.' { c } else { 'x' }));
        } else {
            done.push_str(number);
        }
        rest = after;
    }
    done + rest
}

/// Či je číslo verziou: nie súkromná adresa a prvé tri časti rovnaké. Posledná sa líšiť smie, vydavateľ
/// si do zoznamu nainštalovaných zapíše niekedy inú.
fn is_version(number: &str, version: &str) -> bool {
    let own = version.split('.').take(3);
    number
        .parse::<Ipv4Addr>()
        .is_ok_and(|address| !address.is_private() && number.split('.').take(3).eq(own))
}
