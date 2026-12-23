//! Upratovanie Windows: predinštalované aplikácie, ktoré vie ZORA prihlásenému kontu odobrať a vrátiť.
//!
//! Zoznam ([`App`]) sú údaje zabudované v programe. Odobratie aj vrátenie sa týkajú iba konta: súbory
//! aplikácie ostávajú v počítači, preto na návrat netreba internet. Do Windows sa siaha cez
//! [`Packages`], takže sa celý postup dá skúšať v pamäti.

mod list;
mod removal;

pub use list::{App, EMBEDDED, Level, PREFIX, embedded, load, separate};
pub use removal::{Item, Packages, Removal, Removed, Return, outlook, remove, restore};
