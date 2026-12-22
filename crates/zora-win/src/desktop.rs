//! Vizuálne efekty a voľby Prieskumníka prihláseného konta.

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::UI::Shell::{
    SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHELLSTATEA, SHGetSetSettings, SSF_MASK,
    SSF_SHOWEXTENSIONS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, SPI_GETANIMATION, SPI_GETCLIENTAREAANIMATION, SPI_GETCOMBOBOXANIMATION,
    SPI_GETCURSORSHADOW, SPI_GETDRAGFULLWINDOWS, SPI_GETDROPSHADOW, SPI_GETLISTBOXSMOOTHSCROLLING,
    SPI_GETMENUANIMATION, SPI_GETMENUFADE, SPI_GETSELECTIONFADE, SPI_GETTOOLTIPANIMATION,
    SPI_SETANIMATION, SPI_SETCLIENTAREAANIMATION, SPI_SETCOMBOBOXANIMATION, SPI_SETCURSORSHADOW,
    SPI_SETDRAGFULLWINDOWS, SPI_SETDROPSHADOW, SPI_SETLISTBOXSMOOTHSCROLLING, SPI_SETMENUANIMATION,
    SPI_SETMENUFADE, SPI_SETSELECTIONFADE, SPI_SETTOOLTIPANIMATION, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION, SystemParametersInfoW,
};
use windows_sys::core::BOOL;
use zora_core::catalog::{ExplorerOption, Hive, VisualEffect};
use zora_core::system::SystemError;

use crate::error::check_bool;
use crate::registry::delete_empty;

const ANIMATION_SIZE: u32 = size_of::<ANIMATIONINFO>() as u32;

/// Čísla na čítanie a zápis efektu.
fn actions(effect: VisualEffect) -> [SYSTEM_PARAMETERS_INFO_ACTION; 2] {
    match effect {
        VisualEffect::WindowAnimation => [SPI_GETANIMATION, SPI_SETANIMATION],
        VisualEffect::ClientAreaAnimation => {
            [SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION]
        }
        VisualEffect::MenuAnimation => [SPI_GETMENUANIMATION, SPI_SETMENUANIMATION],
        VisualEffect::MenuFade => [SPI_GETMENUFADE, SPI_SETMENUFADE],
        VisualEffect::ComboBoxAnimation => [SPI_GETCOMBOBOXANIMATION, SPI_SETCOMBOBOXANIMATION],
        VisualEffect::ListBoxSmoothScrolling => {
            [SPI_GETLISTBOXSMOOTHSCROLLING, SPI_SETLISTBOXSMOOTHSCROLLING]
        }
        VisualEffect::SelectionFade => [SPI_GETSELECTIONFADE, SPI_SETSELECTIONFADE],
        VisualEffect::TooltipAnimation => [SPI_GETTOOLTIPANIMATION, SPI_SETTOOLTIPANIMATION],
        VisualEffect::CursorShadow => [SPI_GETCURSORSHADOW, SPI_SETCURSORSHADOW],
        VisualEffect::DropShadow => [SPI_GETDROPSHADOW, SPI_SETDROPSHADOW],
        VisualEffect::DragFullWindows => [SPI_GETDRAGFULLWINDOWS, SPI_SETDRAGFULLWINDOWS],
    }
}

fn animation(enabled: bool) -> ANIMATIONINFO {
    ANIMATIONINFO {
        cbSize: ANIMATION_SIZE,
        iMinAnimate: i32::from(enabled),
    }
}

pub(crate) fn read_effect(effect: VisualEffect) -> Result<bool, SystemError> {
    let [get, _] = actions(effect);
    if effect == VisualEffect::WindowAnimation {
        let mut info = animation(false);
        // SAFETY: táto otázka vypĺňa ANIMATIONINFO, ktorej dĺžka je v oboch určených miestach.
        check_bool(unsafe {
            SystemParametersInfoW(get, ANIMATION_SIZE, (&raw mut info).cast(), 0)
        })?;
        return Ok(info.iMinAnimate != 0);
    }
    let mut value: BOOL = 0;
    // SAFETY: všetky ostatné otázky z `actions` vypĺňajú jednu hodnotu BOOL.
    check_bool(unsafe { SystemParametersInfoW(get, 0, (&raw mut value).cast(), 0) })?;
    Ok(value != 0)
}

/// Zmenu uloží do profilu konta a oznámi spusteným programom.
pub(crate) fn write_effect(effect: VisualEffect, enabled: bool) -> Result<(), SystemError> {
    let [_, set] = actions(effect);
    let mut info = animation(enabled);
    // Windows čaká hodnotu pri rôznych efektoch na rôznom mieste.
    let (number, pointer): (u32, *mut c_void) = match effect {
        VisualEffect::WindowAnimation => (ANIMATION_SIZE, (&raw mut info).cast()),
        VisualEffect::DragFullWindows => (u32::from(enabled), ptr::null_mut()),
        // hodnota je priamo v ukazovateli, Windows cez neho nič nečíta
        _ => (0, ptr::without_provenance_mut(usize::from(enabled))),
    };
    // SAFETY: `pointer` je buď platná ANIMATIONINFO, ktorá volanie prežije, alebo iba hodnota,
    // presne ako to Microsoft pri danom čísle určuje.
    check_bool(unsafe {
        SystemParametersInfoW(set, number, pointer, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)
    })
}

/// Príznak na výber voľby a jej bit v prvom poli `SHELLSTATE`.
fn explorer_flag(option: ExplorerOption) -> (SSF_MASK, i32) {
    match option {
        // fShowExtensions je druhý bit
        ExplorerOption::ShowFileExtensions => (SSF_SHOWEXTENSIONS, 1 << 1),
    }
}

pub(crate) fn read_explorer(option: ExplorerOption) -> bool {
    let (mask, bit) = explorer_flag(option);
    let mut state = SHELLSTATEA::default();
    // SAFETY: `state` je miesto na výsledok; posledná nula znamená čítanie.
    unsafe { SHGetSetSettings(&mut state, mask, 0) };
    state._bitfield1 & bit != 0
}

/// Funkcia výsledok nevracia; či zmena platí, zistí jadro novým čítaním.
pub(crate) fn write_explorer(option: ExplorerOption, enabled: bool) {
    let (mask, bit) = explorer_flag(option);
    let mut state = SHELLSTATEA {
        _bitfield1: if enabled { bit } else { 0 },
        ..Default::default()
    };
    // SAFETY: `state` volanie prežije; `mask` obmedzí zápis na jedinú voľbu.
    unsafe { SHGetSetSettings(&mut state, mask, 1) };
}

/// Kľúče, v ktorých má konto viditeľnosť ikon na ploche. Na čistom konte neexistuje ani jeden.
const ICONS: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons",
];

/// Ak zápis do registra zmenil ikony na ploche, oznámi to Prieskumníkovi; bez toho by plocha ostala,
/// aká bola. Kľúče, ktoré po vrátení ostali prázdne, zmaže.
pub(crate) fn icons_changed(hive: Hive, key: &str) -> Result<(), SystemError> {
    if hive != Hive::CurrentUser || !key.eq_ignore_ascii_case(ICONS[0]) {
        return Ok(());
    }
    for key in ICONS {
        delete_empty(hive, key)?;
    }
    // SAFETY: táto správa nemá údaje, oba ukazovatele majú byť nulové.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            ptr::null(),
            ptr::null(),
        )
    };
    Ok(())
}
