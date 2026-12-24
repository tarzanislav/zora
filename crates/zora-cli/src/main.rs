//! Vývojový program `zora-cli`. Do vydania nepatrí, používateľ dostane iba `Zora.exe`.

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run() -> Result<ExitCode, String> {
    use zora_core::catalog::Scope;
    use zora_core::programs::Day;
    use zora_core::startup::with_programs;
    use zora_helper::access::FolderAccess;
    use zora_helper::supply::Shop;
    use zora_helper::windows::{Installed, Internet, Start, data_folder, start};

    let window = match start()? {
        Start::Helper(code) => return Ok(code),
        Start::Window(window) => window,
    };
    match window.folder_access() {
        FolderAccess::OnlyAdministrators | FolderAccess::ThisAccount => {}
        FolderAccess::Others => {
            println!("Upozornenie: súbory v priečinku programu môžu meniť aj iné bežné kontá.");
        }
        FolderAccess::Unknown(reason) => {
            println!("Kto môže meniť súbory v priečinku programu, sa nedá zistiť: {reason}.");
        }
    }
    let catalog = zora_core::catalog::embedded().map_err(|problems| {
        let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
        format!("Katalóg je chybný:\n{}", lines.join("\n"))
    })?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let found = zora_win::startup::list(&[Scope::Account, Scope::Computer], true);
    let settings = with_programs(&catalog.settings, &found.programs);
    let mut session = window.session(&settings, 0);
    let mut ask = || {
        eprint!("Heslo ku kontu na serveri (nezobrazí sa; prázdne znamená, že konto heslo nemá): ");
        zora_win::console::read_secret()
    };
    let mut network = zora_cli::Network {
        ask: &mut ask,
        connect: |drive, secret| Box::new(zora_win::Connector::new(drive, secret)),
    };
    let programs = zora_core::programs::embedded().map_err(|_| "Zoznam programov je chybný.")?;
    let goods = zora_cli::Goods {
        shop: Shop {
            programs: &programs.programs,
            inventory: &Installed::WINDOW,
            source: &Internet,
            today: Day::today(),
        },
        beside: window.program_folder().map(ToOwned::to_owned),
        data: data_folder(),
    };
    let out = &mut std::io::stdout();
    let ok = zora_cli::run(&args, &mut session, &mut network, &goods, out)?;
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("zora-cli funguje iba vo Windows");
    ExitCode::FAILURE
}
