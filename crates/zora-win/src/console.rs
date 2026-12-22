//! Heslo z príkazového riadka, pre vývojový program `zora-cli`.

use std::hint::black_box;
use std::io;

use windows_sys::Win32::System::Console::{
    ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode,
};
use zora_core::secret::Secret;

/// Prečíta riadok zo vstupu. V konzole sa pri písaní nič neukazuje.
///
/// Riadok ostane až do konca programu aj vo vyrovnávacej pamäti štandardnej knižnice, tú prepísať
/// nevieme. `Zora.exe` túto cestu nepoužíva.
pub fn read_secret() -> Result<Secret, String> {
    // SAFETY: funkcia iba vráti značku vstupu, zatvárať sa nemá.
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let mut mode = 0;
    // SAFETY: `mode` je miesto na výsledok; keď vstup nie je konzola, funkcia iba zlyhá.
    let console = unsafe { GetConsoleMode(input, &mut mode) } != 0;
    if console {
        // SAFETY: vstup je konzola.
        unsafe { SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT) };
    }
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    if console {
        // SAFETY: vstup je konzola a dostane späť svoj pôvodný režim.
        unsafe { SetConsoleMode(input, mode) };
        eprintln!();
    }
    let secret = Secret::new(line.trim_end_matches(['\r', '\n']));
    let mut line = line.into_bytes();
    line.fill(0);
    black_box(&mut line);
    // Pôvodná chyba by mohla povedať niečo o tom, čo sa čítalo.
    read.map_err(|_| "Heslo sa nedá prečítať.")?;
    Ok(secret?)
}
