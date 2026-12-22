//! Vývojový program `zora-cli`. Do vydania nepatrí, používateľ dostane iba `Zora.exe`.

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut computer = zora_win::ThisComputer;
    let folder = std::path::Path::new(".");
    match zora_cli::run(&args, &mut computer, folder, &mut std::io::stdout()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("zora-cli funguje iba vo Windows");
    ExitCode::FAILURE
}
