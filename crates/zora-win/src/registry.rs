//! Register, vždy v 64-bitovom pohľade.

use std::ptr;

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY,
    REG_CREATED_NEW_KEY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_QWORD,
    REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW,
    RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegFlushKey, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW,
};
use zora_core::catalog::{Hive, RegistryData};
use zora_core::system::SystemError;

use crate::error::{check, error, wide};

/// Najväčší údaj, ktorý sa číta. Dlhší text by sa do záznamu vrátenia aj tak nezmestil.
const MAX_DATA: u32 = 64 * 1024 + 2;

/// Prečíta hodnotu; `None` znamená, že hodnota alebo celý kľúč neexistuje.
pub(crate) fn read(
    hive: Hive,
    key: &str,
    value: &str,
) -> Result<Option<RegistryData>, SystemError> {
    let Some(key) = Key::open(hive, key, KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    match key.get(value, MAX_DATA)? {
        Some((kind, bytes)) => decode(kind, &bytes)
            .map(Some)
            .ok_or(SystemError::UnexpectedType),
        None => Ok(None),
    }
}

/// Zapíše hodnotu a podľa potreby vytvorí kľúč; `None` hodnotu zmaže. Prázdny kľúč po zmazaní
/// ostáva: nedá sa zistiť, či tam nebol aj predtým, a nič neovplyvňuje.
pub(crate) fn write(
    hive: Hive,
    key: &str,
    value: &str,
    data: Option<&RegistryData>,
) -> Result<(), SystemError> {
    if let Some(data) = data {
        let (kind, bytes) = encode(data)?;
        Key::create(hive, key)?.0.set(value, kind, &bytes)
    } else if let Some(key) = Key::open(hive, key, KEY_SET_VALUE)? {
        key.delete(value)
    } else {
        Ok(())
    }
}

/// Otvorený kľúč; zatvorí sa sám.
pub(crate) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: kľúč otvoril `open` alebo `create`, patrí iba tejto hodnote a zatvára sa raz.
        unsafe { RegCloseKey(self.0) };
    }
}

fn root(hive: Hive) -> HKEY {
    match hive {
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        Hive::CurrentUser => HKEY_CURRENT_USER,
    }
}

impl Key {
    /// Otvorí kľúč iba s právami `access`; `None`, keď neexistuje.
    pub(crate) fn open(
        hive: Hive,
        key: &str,
        access: REG_SAM_FLAGS,
    ) -> Result<Option<Self>, SystemError> {
        let path = wide(key)?;
        let access = access | KEY_WOW64_64KEY;
        let mut handle: HKEY = ptr::null_mut();
        // SAFETY: `path` je ukončený nulou, `handle` je miesto na výsledok; oboje volanie prežije.
        let code = unsafe { RegOpenKeyExW(root(hive), path.as_ptr(), 0, access, &mut handle) };
        match code {
            ERROR_SUCCESS => Ok(Some(Self(handle))),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            _ => Err(error(code)),
        }
    }

    /// Značka kľúča pre funkcie Windows; platí, kým žije `self`.
    pub(crate) fn raw(&self) -> HKEY {
        self.0
    }

    pub(crate) fn exists(hive: Hive, key: &str) -> Result<bool, SystemError> {
        Self::open(hive, key, KEY_QUERY_VALUE).map(|key| key.is_some())
    }

    /// Otvorí kľúč na zápis hodnôt, a ak neexistuje, vytvorí ho. Povie aj, či vznikol až teraz.
    pub(crate) fn create(hive: Hive, key: &str) -> Result<(Self, bool), SystemError> {
        let path = wide(key)?;
        let mut handle: HKEY = ptr::null_mut();
        let mut origin = 0;
        // SAFETY: `path` je ukončený nulou, `handle` a `origin` sú miesta na výsledok; všetko
        // volanie prežije. Nulové ukazovatele sú povolené: druh kľúča a zabezpečenie (zdedí sa).
        check(unsafe {
            RegCreateKeyExW(
                root(hive),
                path.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_WOW64_64KEY,
                ptr::null(),
                &mut handle,
                &mut origin,
            )
        })?;
        Ok((Self(handle), origin == REG_CREATED_NEW_KEY))
    }

    /// Typ a údaj hodnoty, presne ako je uložený; `None`, keď hodnota neexistuje. Údaj dlhší než
    /// `max` bajtov je chyba.
    pub(crate) fn get(
        &self,
        value: &str,
        max: u32,
    ) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>, SystemError> {
        let name = wide(value)?;
        let mut kind = 0;
        let mut size = max;
        let mut data = vec![0; max as usize];
        // SAFETY: kľúč je otvorený, `name` je ukončený nulou a `size` je skutočná dĺžka `data`,
        // takže Windows nezapíše viac, než sa tam zmestí.
        let code = unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut size,
            )
        };
        match code {
            ERROR_SUCCESS => {
                data.truncate(size as usize);
                Ok(Some((kind, data)))
            }
            ERROR_FILE_NOT_FOUND => Ok(None),
            ERROR_MORE_DATA => Err(SystemError::Other(
                "údaj v registri je dlhší, než ZORA číta".to_owned(),
            )),
            _ => Err(error(code)),
        }
    }

    pub(crate) fn set(
        &self,
        value: &str,
        kind: REG_VALUE_TYPE,
        data: &[u8],
    ) -> Result<(), SystemError> {
        let name = wide(value)?;
        let size = u32::try_from(data.len()).map_err(|_| SystemError::UnexpectedType)?;
        // SAFETY: kľúč je otvorený, `name` je ukončený nulou a `size` je presná dĺžka `data`.
        check(unsafe { RegSetValueExW(self.0, name.as_ptr(), 0, kind, data.as_ptr(), size) })
    }

    /// Názvy podkľúčov.
    pub(crate) fn names(&self) -> Result<Vec<String>, SystemError> {
        let mut names = Vec::new();
        for index in 0.. {
            // Názov kľúča má najviac 255 znakov.
            let mut name = [0; 256];
            let mut size = name.len() as u32;
            // SAFETY: kľúč je otvorený, `name` je miesto na výsledok a `size` jeho skutočná dĺžka;
            // druh kľúča ani čas zmeny netreba, tie ukazovatele smú byť nulové.
            let code = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut size,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            match code {
                ERROR_NO_MORE_ITEMS => break,
                code => check(code)?,
            }
            let name = name.get(..size as usize).unwrap_or_default();
            names.push(String::from_utf16_lossy(name));
        }
        Ok(names)
    }

    /// Názvy hodnôt.
    pub(crate) fn value_names(&self) -> Result<Vec<String>, SystemError> {
        let mut names = Vec::new();
        // Názov hodnoty má najviac 16 383 znakov.
        let mut name = vec![0; 16 * 1024];
        for index in 0.. {
            let mut size = name.len() as u32;
            // SAFETY: kľúč je otvorený, `name` je miesto na výsledok a `size` jeho skutočná dĺžka;
            // druh ani samotný údaj netreba, tie ukazovatele smú byť nulové.
            let code = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut size,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            match code {
                ERROR_NO_MORE_ITEMS => break,
                code => check(code)?,
            }
            let name = name.get(..size as usize).unwrap_or_default();
            names.push(String::from_utf16_lossy(name));
        }
        Ok(names)
    }

    /// Počká, kým sú zmeny kľúča na disku.
    pub(crate) fn flush(&self) -> Result<(), SystemError> {
        // SAFETY: kľúč je otvorený.
        check(unsafe { RegFlushKey(self.0) })
    }

    /// Či kľúč nemá podkľúče ani hodnoty.
    fn is_empty(&self) -> Result<bool, SystemError> {
        let (mut keys, mut values) = (0, 0);
        // SAFETY: kľúč je otvorený, `keys` a `values` sú miesta na výsledok; ostatné údaje netreba,
        // tie ukazovatele smú byť nulové.
        check(unsafe {
            RegQueryInfoKeyW(
                self.0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
                &mut keys,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut values,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })?;
        Ok(keys == 0 && values == 0)
    }

    pub(crate) fn delete(&self, value: &str) -> Result<(), SystemError> {
        let name = wide(value)?;
        // SAFETY: kľúč je otvorený a `name` je ukončený nulou.
        match unsafe { RegDeleteValueW(self.0, name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            code => check(code),
        }
    }
}

/// Zmaže kľúč bez podkľúčov aj s jeho hodnotami; chýbajúci neprekáža.
pub(crate) fn delete_key(hive: Hive, key: &str) -> Result<(), SystemError> {
    let path = wide(key)?;
    // SAFETY: `path` je ukončený nulou.
    match unsafe { RegDeleteKeyExW(root(hive), path.as_ptr(), KEY_WOW64_64KEY, 0) } {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        code => check(code),
    }
}

/// Zmaže kľúč, ak v ňom nič nie je.
pub(crate) fn delete_empty(hive: Hive, key: &str) -> Result<(), SystemError> {
    match Key::open(hive, key, KEY_QUERY_VALUE)? {
        Some(open) if open.is_empty()? => delete_key(hive, key),
        _ => Ok(()),
    }
}

/// Údaj pre register; text aj s ukončovacou nulou.
pub(crate) fn encode(data: &RegistryData) -> Result<(REG_VALUE_TYPE, Vec<u8>), SystemError> {
    let text = |text| Ok(wide(text)?.into_iter().flat_map(u16::to_le_bytes).collect());
    Ok(match data {
        RegistryData::Dword(number) => (REG_DWORD, number.to_le_bytes().to_vec()),
        RegistryData::Qword(number) => (REG_QWORD, number.to_le_bytes().to_vec()),
        RegistryData::String(string) => (REG_SZ, text(string)?),
        RegistryData::ExpandString(string) => (REG_EXPAND_SZ, text(string)?),
    })
}

/// Register nezaručuje, že dĺžka údaja sedí s typom, ani že text je platný a končí sa nulou.
/// Čo by ZORA nevedela zapísať späť rovnaké, je `None`.
pub(crate) fn decode(kind: REG_VALUE_TYPE, bytes: &[u8]) -> Option<RegistryData> {
    match kind {
        REG_DWORD => Some(RegistryData::Dword(u32::from_le_bytes(
            bytes.try_into().ok()?,
        ))),
        REG_QWORD => Some(RegistryData::Qword(u64::from_le_bytes(
            bytes.try_into().ok()?,
        ))),
        REG_SZ => decode_text(bytes).map(RegistryData::String),
        REG_EXPAND_SZ => decode_text(bytes).map(RegistryData::ExpandString),
        _ => None,
    }
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    let (units, []) = bytes.as_chunks::<2>() else {
        return None;
    };
    let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let units = units.strip_suffix(&[0]).unwrap_or(&units);
    String::from_utf16(units)
        .ok()
        .filter(|text| !text.contains('\0'))
}
