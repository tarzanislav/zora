//! Jediné miesto, kde ZORA volá Windows: register, služby, napájanie, časové pásmo, vizuálne
//! efekty, Lepkavé klávesy, Prieskumník, zvuky, názov počítača, pracovnej skupiny a disku, sieťové
//! disky a údaje k nim, programy po štarte, aplikácie na pozadí, bod
//! obnovenia, súčasť SMB 1, počiatočné nastavenia prehliadačov, prehľad počítača, reštart, stiahnutie,
//! inštalácia a zoznam programov, balíky aplikácií konta, práva, spojenie s druhou časťou programu,
//! odtlačky súborov, overenie podpísaného balíka a čítanie pre Dohľad.
//!
//! Volajú sa iba zdokumentované funkcie Windows. Spustiť vie ZORA samu seba a s právami správcu
//! overený inštalátor alebo odinštalátor ([`launch`]). Prieskumníka vie požiadať, aby ukázal súbor, ten
//! sa však pritom neotvorí, a bez práv správcu vie otvoriť šesť miest v Nastaveniach a stránku s novou
//! verziou ZORY.
//!
//! Ostatné časti majú `unsafe` zakázané. Tu je povolené, ale každý blok musí mať komentár
//! `SAFETY` s dôvodom, prečo je volanie bezpečné; stráži to clippy (pozri `Cargo.toml`).
//!
//! Na iných systémoch je táto časť prázdna, aby sa zvyšok dal prekladať a skúšať všade.

#![cfg(windows)]
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod background;
mod browsers;
pub mod computer;
pub mod console;
mod desktop;
pub mod diagnostics;
pub mod download;
mod drive;
mod error;
mod facts;
pub mod files;
pub mod hash;
pub mod installed;
#[cfg(feature = "kluce")]
pub mod keys;
pub mod launch;
mod library;
pub mod measure;
pub mod names;
mod network;
pub mod package;
pub mod packages;
pub mod pipe;
mod power;
mod privilege;
pub mod process;
mod program_file;
pub mod records;
mod registry;
mod restore_point;
pub mod screen;
pub mod security;
mod service;
pub mod shell;
pub mod shutdown;
mod smb1;
mod sounds;
pub mod startup;
mod sticky_keys;
#[cfg(test)]
mod tests;
mod time_zone;
mod trust;
pub mod vault;
pub mod version;
mod volume;
pub mod watch;
mod wmi;

pub use drive::Connector;
use zora_core::names::Name;
use zora_core::state::{Place, State};
use zora_core::system::{Reading, System, SystemError, Windows};

/// Počítač, na ktorom program beží.
///
/// Nastavenia konta sa týkajú konta, pod ktorým program beží.
#[derive(Debug, Default)]
pub struct ThisComputer;

impl System for ThisComputer {
    fn windows(&self) -> Result<Windows, SystemError> {
        version::read()
    }

    fn read(&self, place: &Place) -> Result<Reading, SystemError> {
        let state = match place {
            Place::Registry { hive, key, value } => {
                State::Registry(registry::read(*hive, key, value)?)
            }
            Place::Service(name) => return service::read(name),
            Place::Power { subgroup, setting } => return power::read(subgroup, setting),
            Place::TimeZone => State::TimeZone(time_zone::read()?),
            Place::SystemParameter(effect) => State::Switch(desktop::read_effect(*effect)?),
            Place::Explorer(option) => State::Switch(desktop::read_explorer(*option)),
            Place::Sounds => return sounds::read(),
            Place::StickyKeysShortcut => return sticky_keys::read(),
            Place::Workgroup => return network::read_workgroup(),
            Place::ComputerName => return network::read_computer(),
            Place::VolumeLabel => State::Label(volume::read()?),
            Place::NetworkLogin(server) => return drive::read_login(server),
            Place::NetworkDrive(letter) => return drive::read_drive(*letter),
            Place::BackgroundApp(package) => return background::read(package),
            Place::Startup(item) => return startup::read(item),
            Place::RestorePoint => return restore_point::read(),
            Place::Smb1 => return smb1::read(),
            Place::InitialPreferences(browser) => return browsers::read(*browser),
        };
        Ok(Reading::Found(state))
    }

    fn time_zone_name(&self, id: &str) -> Option<String> {
        time_zone::display_name(id)
    }

    fn active_name(&self) -> Option<Name> {
        network::active_name().ok()
    }

    fn obstacle(&self, place: &Place) -> Option<String> {
        match place {
            // Nastavenie je v pláne napájania aj bez karty.
            Place::Power { setting, .. } if setting == power::WIFI => {
                (facts::wifi() == Some(false)).then(|| "počítač nemá Wi-Fi".to_owned())
            }
            Place::RestorePoint => restore_point::obstacle(),
            _ => None,
        }
    }

    fn remark(&self, place: &Place) -> Option<String> {
        match place {
            Place::RestorePoint => restore_point::remark(),
            Place::Smb1 => smb1::remark(),
            Place::InitialPreferences(browser) => browsers::remark(*browser),
            _ => None,
        }
    }

    fn is_own(&self, place: &Place, state: &State) -> bool {
        browsers::is_own(place, state)
    }

    fn write(&mut self, place: &Place, state: &State) -> Result<(), SystemError> {
        match (place, state) {
            (Place::Registry { hive, key, value }, State::Registry(data)) => {
                registry::write(*hive, key, value, data.as_ref())?;
                desktop::icons_changed(*hive, key)
            }
            (Place::Service(name), State::Service(state)) => service::write(name, state),
            (Place::Power { subgroup, setting }, State::Power(plans)) => {
                power::write(subgroup, setting, plans)
            }
            (Place::TimeZone, State::TimeZone(zone)) => time_zone::write(zone),
            (Place::SystemParameter(effect), State::Switch(enabled)) => {
                desktop::write_effect(*effect, *enabled)
            }
            (Place::Explorer(option), State::Switch(enabled)) => {
                desktop::write_explorer(*option, *enabled);
                Ok(())
            }
            (Place::Sounds, State::Sounds(sounds)) => sounds::write(sounds),
            (Place::StickyKeysShortcut, State::Switch(enabled)) => sticky_keys::write(*enabled),
            (Place::Workgroup, State::Name(name)) => network::write_workgroup(name),
            (Place::ComputerName, State::Name(name)) => network::write_computer(name),
            (Place::VolumeLabel, State::Label(label)) => volume::write(label),
            // Zapamätať údaje vie iba `Connector`, ktorý dostal heslo.
            (Place::NetworkLogin(server), State::NetworkLogin(None)) => drive::forget(server),
            (Place::NetworkDrive(letter), State::NetworkDrive(Some(connection))) => {
                drive::add(*letter, &connection.path)
            }
            (Place::NetworkDrive(letter), State::NetworkDrive(None)) => drive::remove(*letter),
            (Place::BackgroundApp(package), State::BackgroundApp(now)) => {
                background::write(package, now)
            }
            (Place::Startup(item), State::Startup(mark)) => startup::write(item, mark),
            (Place::RestorePoint, State::RestorePoint(now)) => restore_point::write(*now),
            (Place::Smb1, State::Smb1(parts)) => smb1::write(parts),
            (Place::InitialPreferences(browser), State::File(text)) => {
                browsers::write(*browser, text.as_deref())
            }
            _ => Err(SystemError::UnexpectedType),
        }
    }
}
