//! Záznamy zmien počítača v registri: `HKLM\SOFTWARE\Zora`, na každý beh jeden podkľúč.
//!
//! Do `HKLM\SOFTWARE` zapisujú iba správcovia a systém, čítať smie každý. Bežné konto tam nič
//! nevytvorí ani nezmení, takže netreba overovať, kto kľúč vytvoril. Cesta nezávisí od premenných
//! prostredia.

use windows_sys::Win32::System::Registry::{
    KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::system::SystemError;

use crate::registry::{self, Key, decode, delete_empty, delete_key, encode};

/// Jediná hodnota v kľúči behu alebo programu: záznam ako text JSON.
const VALUE: &str = "Zaznam";

/// Najdlhší záznam v bajtoch. Skutočný má niekoľko KB a 1 MB je najviac, čo má mať jedna hodnota
/// registra.
const MAX_RECORD: u32 = 1024 * 1024;

/// Hodnota priamo v hlavnom kľúči: ako dopadol posledný beh bez otázok s právami správcu.
const LAST_RUN: &str = "PoslednyBeh";

/// Hodnota tamtiež: najvyššie číslo zoznamu programov, s akým sa v počítači inštalovalo.
const NEWEST_LIST: &str = "ZoznamProgramov";

/// Najdlhší výsledok behu v znakoch. Je to krátky text pre človeka, nie záznam.
const MAX_LAST_RUN: usize = 4000;

/// Hodnota tamtiež: kde a prečo naposledy spadla časť s právami správcu.
const LAST_ERROR: &str = "PoslednaChyba";

/// Najdlhší text o páde v znakoch.
const MAX_LAST_ERROR: usize = 1000;

/// Záznamy zmien počítača.
#[derive(Debug)]
pub struct ComputerRecords {
    pub(crate) key: &'static str,
}

impl Default for ComputerRecords {
    fn default() -> Self {
        Self {
            key: r"SOFTWARE\Zora",
        }
    }
}

impl ComputerRecords {
    fn run(&self, number: u64) -> String {
        format!(r"{}\{number}", self.key)
    }

    /// Názvy všetkých podkľúčov.
    pub fn names(&self) -> Result<Vec<String>, SystemError> {
        match Key::open(Hive::LocalMachine, self.key, KEY_ENUMERATE_SUB_KEYS)? {
            Some(key) => key.names(),
            None => Ok(Vec::new()),
        }
    }

    /// Vytvorí kľúč behu; `false`, keď už existuje.
    pub fn claim(&self, number: u64) -> Result<bool, SystemError> {
        Ok(Key::create(Hive::LocalMachine, &self.run(number))?.1)
    }

    /// Prečíta záznam; `None`, keď sa do behu ešte nezapísal.
    pub fn read(&self, number: u64) -> Result<Option<String>, SystemError> {
        let key = self.open(number, KEY_QUERY_VALUE)?;
        match key.get(VALUE, MAX_RECORD)? {
            None => Ok(None),
            Some((kind, bytes)) => match decode(kind, &bytes) {
                Some(RegistryData::String(text)) => Ok(Some(text)),
                _ => Err(SystemError::UnexpectedType),
            },
        }
    }

    /// Zapíše záznam a počká, kým je na disku. Zmena nastavenia môže byť v inom súbore registra
    /// a po výpadku by na disku mohla byť skôr než záznam o nej.
    pub fn write(&self, number: u64, text: &str) -> Result<(), SystemError> {
        let (_, bytes) = encode(&RegistryData::String(text.to_owned()))?;
        if bytes.len() > MAX_RECORD as usize {
            return Err(SystemError::Other("záznam je príliš veľký".to_owned()));
        }
        let key = self.open(number, KEY_SET_VALUE | KEY_QUERY_VALUE)?;
        key.set(VALUE, REG_SZ, &bytes)?;
        key.flush()
    }

    /// Zmaže kľúč behu; chýbajúci neprekáža.
    pub fn remove(&self, number: u64) -> Result<(), SystemError> {
        delete_key(Hive::LocalMachine, &self.run(number))
    }

    /// Zapíše krátky výsledok behu. Je iba jeden, predošlý sa nahradí, a pridlhý sa skráti.
    pub fn write_last_run(&self, text: &str) -> Result<(), SystemError> {
        self.write_text(LAST_RUN, text, MAX_LAST_RUN)
    }

    /// Zapíše, prečo časť s právami správcu spadla. Tiež je iba jeden a skráti sa.
    pub fn write_last_error(&self, text: &str) -> Result<(), SystemError> {
        self.write_text(LAST_ERROR, text, MAX_LAST_ERROR)
    }

    fn write_text(&self, value: &str, text: &str, max: usize) -> Result<(), SystemError> {
        let text = text.chars().take(max).collect();
        let (kind, bytes) = encode(&RegistryData::String(text))?;
        let (key, _) = Key::create(Hive::LocalMachine, self.key)?;
        key.set(value, kind, &bytes)
    }

    /// Krátky výsledok posledného behu a posledný pád; čo chýba alebo sa nedá prečítať, je `None`.
    pub fn last_texts(&self) -> [Option<String>; 2] {
        [LAST_RUN, LAST_ERROR].map(|value| {
            match registry::read(Hive::LocalMachine, self.key, value) {
                Ok(Some(RegistryData::String(text))) => Some(text),
                _ => None,
            }
        })
    }

    /// Najvyššie číslo zoznamu programov, s akým sa inštalovalo; nula, keď ešte s nijakým.
    pub fn newest_list(&self) -> Result<u32, SystemError> {
        match registry::read(Hive::LocalMachine, self.key, NEWEST_LIST)? {
            None => Ok(0),
            Some(RegistryData::Dword(number)) => Ok(number),
            Some(_) => Err(SystemError::UnexpectedType),
        }
    }

    /// Zapíše číslo zoznamu programov.
    pub fn remember_list(&self, number: u32) -> Result<(), SystemError> {
        let number = RegistryData::Dword(number);
        registry::write(Hive::LocalMachine, self.key, NEWEST_LIST, Some(&number))
    }

    fn open(&self, number: u64, access: u32) -> Result<Key, SystemError> {
        Key::open(Hive::LocalMachine, &self.run(number), access)?
            .ok_or_else(|| SystemError::Other("záznam behu zmizol".to_owned()))
    }
}

/// Záznamy o programoch, ktoré pridala ZORA: `HKLM\SOFTWARE\Zora\Programy`, na každý program jeden
/// podkľúč. S vracaním nastavení nesúvisia.
#[derive(Debug)]
pub struct ProgramRecords {
    pub(crate) key: &'static str,
}

impl Default for ProgramRecords {
    fn default() -> Self {
        Self {
            key: r"SOFTWARE\Zora\Programy",
        }
    }
}

impl ProgramRecords {
    /// Všetky záznamy: označenie programu a text.
    pub fn all(&self) -> Result<Vec<(String, String)>, SystemError> {
        let Some(key) = Key::open(Hive::LocalMachine, self.key, KEY_ENUMERATE_SUB_KEYS)? else {
            return Ok(Vec::new());
        };
        let read = |id: String| {
            let path = format!(r"{}\{id}", self.key);
            let text = match registry::read(Hive::LocalMachine, &path, VALUE)? {
                Some(RegistryData::String(text)) => text,
                _ => return Err(SystemError::UnexpectedType),
            };
            Ok((id, text))
        };
        key.names()?.into_iter().map(read).collect()
    }

    /// Zapíše záznam a počká, kým je na disku; `None` ho zmaže.
    pub fn write(&self, id: &str, text: Option<&str>) -> Result<(), SystemError> {
        if id.contains('\\') {
            return Err(SystemError::UnexpectedType);
        }
        let path = format!(r"{}\{id}", self.key);
        let Some(text) = text else {
            delete_key(Hive::LocalMachine, &path)?;
            return delete_empty(Hive::LocalMachine, self.key);
        };
        let (kind, bytes) = encode(&RegistryData::String(text.to_owned()))?;
        let (key, _) = Key::create(Hive::LocalMachine, &path)?;
        key.set(VALUE, kind, &bytes)?;
        key.flush()
    }
}
