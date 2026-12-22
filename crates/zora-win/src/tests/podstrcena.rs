//! Podstrčená knižnica pre skúšku `crates/zora-cli/tests/skryta-cast.ps1`. Keď ju niektorý program
//! načíta, nechá po sebe súbor so svojím názvom. K ZORE nepatrí, zostavuje ju iba skúška.
//!
//! S nastavením `kontrola` je to naopak program bez ochrany, ktorý načíta knižnicu podľa parametra
//! a vypíše, odkiaľ. Bez neho by skúška nevedela, či nástraha vôbec funguje.

use std::ffi::c_void;

unsafe extern "system" {
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
}

fn path(module: *mut c_void) -> String {
    let mut name = [0; 1024];
    // SAFETY: `name` je miesto na výsledok a jeho dĺžka je skutočná.
    let length = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), 1024) };
    String::from_utf16_lossy(&name[..length as usize])
}

#[cfg(kontrola)]
fn main() {
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
    }
    let name = std::env::args().nth(1).expect("názov knižnice");
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: `name` je ukončený nulou.
    let module = unsafe { LoadLibraryW(name.as_ptr()) };
    if !module.is_null() {
        println!("{}", path(module));
    }
}

#[cfg(not(kontrola))]
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason == 1 {
        let name = path(module);
        let name = name.rsplit('\\').next().unwrap_or("neznama");
        let _ = std::fs::write(format!(r"{}\{name}", env!("ZORA_NACITANE")), "");
    }
    1
}
