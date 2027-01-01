//! Heslo z príkazového riadka, pre `zora-cli` a nástroj vlastníka.

use std::fs::File;
use std::hint::black_box;
use std::io::{self, Read};
use std::os::windows::io::AsHandle;
use std::ptr;

use windows_sys::Win32::System::Console::{
    ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, GetConsoleMode, GetStdHandle,
    ReadConsoleW, STD_INPUT_HANDLE, SetConsoleMode,
};
use zora_core::secret::Secret;

/// Viac znakov, než má najdlhšie prijaté heslo aj s koncom riadka.
const UNITS: usize = 1024;

/// Pôvodná chyba by mohla povedať niečo o tom, čo sa čítalo.
const UNREADABLE: &str = "Heslo sa nedá prečítať.";

/// Prečíta riadok zo vstupu. V konzole sa pri písaní nič neukazuje.
///
/// Číta sa priamo, nie cez štandardnú knižnicu: z jej vyrovnávacej pamäte by sa heslo prepísať nedalo.
pub fn read_secret() -> Result<Secret, String> {
    // SAFETY: funkcia iba vráti značku vstupu, zatvárať sa nemá.
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let mut mode = 0;
    // SAFETY: `mode` je miesto na výsledok; keď vstup nie je konzola, funkcia iba zlyhá.
    if unsafe { GetConsoleMode(input, &mut mode) } == 0 {
        return read_piped();
    }
    let hidden = (mode | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT) & !ENABLE_ECHO_INPUT;
    // SAFETY: vstup je konzola.
    if unsafe { SetConsoleMode(input, hidden) } == 0 {
        return Err(UNREADABLE.to_owned());
    }
    let (mut units, mut count) = ([0_u16; UNITS], 0);
    // SAFETY: vstup je konzola, `units` má presne uvedenú dĺžku, `count` je miesto na výsledok a zvláštne
    // ovládanie netreba.
    let read = unsafe {
        ReadConsoleW(
            input,
            units.as_mut_ptr().cast(),
            UNITS as u32,
            &mut count,
            ptr::null(),
        )
    };
    // SAFETY: vstup je konzola a dostane späť svoj pôvodný režim.
    unsafe { SetConsoleMode(input, mode) };
    eprintln!();
    let line = &units[..UNITS.min(count as usize)];
    let end = line.iter().position(|unit| [13, 10].contains(unit));
    // Bez konca riadka by to bola iba časť hesla.
    let secret = match end {
        Some(end) if read != 0 => String::from_utf16(&line[..end])
            .map_err(|_| UNREADABLE.to_owned())
            .and_then(wrap),
        _ => Err(UNREADABLE.to_owned()),
    };
    units.fill(0);
    black_box(&mut units);
    secret
}

/// Riadok zo súboru alebo z iného programu, v UTF-8. Číta sa po bajte, aby ďalší riadok ostal na ďalšie
/// volanie.
fn read_piped() -> Result<Secret, String> {
    let input = io::stdin().as_handle().try_clone_to_owned();
    let mut input = File::from(input.map_err(|_| UNREADABLE)?);
    let mut line = Vec::with_capacity(UNITS);
    let mut byte = [0];
    while line.len() < UNITS && input.read(&mut byte).map_err(|_| UNREADABLE)? == 1 {
        if byte == *b"\n" {
            break;
        }
        line.push(byte[0]);
    }
    if line.ends_with(b"\r") {
        line.pop();
    }
    match String::from_utf8(line) {
        Ok(text) => wrap(text),
        Err(error) => {
            wipe(error.into_bytes());
            Err(UNREADABLE.to_owned())
        }
    }
}

/// Prevezme heslo a pôvodný text prepíše.
fn wrap(text: String) -> Result<Secret, String> {
    let secret = Secret::new(&text);
    wipe(text.into_bytes());
    Ok(secret?)
}

fn wipe(mut bytes: Vec<u8>) {
    bytes.fill(0);
    black_box(&mut bytes);
}
