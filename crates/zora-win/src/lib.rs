//! Jediné miesto, kde ZORA volá Windows (register, služby, napájanie, časové pásmo…).
//!
//! Zatiaľ prázdne. Volania pribudnú spolu s prvými dvoma nastaveniami.
//!
//! Ostatné časti majú `unsafe` zakázané. Tu je povolené, ale každý blok musí mať komentár
//! `SAFETY` s dôvodom, prečo je volanie bezpečné; stráži to clippy (pozri `Cargo.toml`).
