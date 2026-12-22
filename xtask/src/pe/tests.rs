//! Skúšky na ručne zostavených bajtoch, nezávislých od prekladača.

use super::*;

const PE: usize = 0x80;
const OPTIONAL: usize = PE + 24;
const SECTION: usize = OPTIONAL + 240;
const RAW: usize = 0x400;
/// Adresa jedinej časti v pamäti; zámerne iná ako miesto v súbore.
const VIRTUAL: usize = 0x1000;
const LOAD_CONFIG: usize = RAW;
const IMPORTS: usize = RAW + 0x100;
const DELAYED: usize = RAW + 0x180;
const NAMES: usize = RAW + 0x200;

/// Najmenší program, ktorý spĺňa všetky požiadavky.
struct Sample(Vec<u8>);

impl Sample {
    fn good() -> Self {
        let mut s = Self(vec![0; 0x800]);
        s.text(0, b"MZ").u32(0x3c, PE as u32).text(PE, b"PE\0\0");
        s.u16(PE + 4, MACHINE_X64).u16(PE + 6, 1).u16(PE + 20, 240);
        s.u16(OPTIONAL, MAGIC_PE32_PLUS)
            .u32(OPTIONAL + 60, RAW as u32);
        s.u16(OPTIONAL + 68, SUBSYSTEM_GUI)
            .u16(OPTIONAL + 70, 0x4160);
        s.u32(OPTIONAL + 108, 16);
        s.directory(DIRECTORY_IMPORT, IMPORTS)
            .directory(DIRECTORY_LOAD_CONFIG, LOAD_CONFIG)
            .directory(DIRECTORY_DELAY_IMPORT, DELAYED);
        s.u32(SECTION + 8, 0x400).u32(SECTION + 12, VIRTUAL as u32);
        s.u32(SECTION + 16, 0x400).u32(SECTION + 20, RAW as u32);
        s.u32(LOAD_CONFIG, 320).u16(LOAD_CONFIG + 78, 0x800);
        s.u32(LOAD_CONFIG + 144, 0x0001_0500);
        s.library(IMPORTS + 12, NAMES, b"KERNEL32.dll\0");
        s.library(IMPORTS + 20 + 12, NAMES + 32, b"msvcrt.dll\0");
        s.library(DELAYED + 4, NAMES + 64, b"POWRPROF.dll\0");
        s
    }

    fn text(&mut self, at: usize, bytes: &[u8]) -> &mut Self {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
        self
    }

    fn u16(&mut self, at: usize, value: u16) -> &mut Self {
        self.text(at, &value.to_le_bytes())
    }

    fn u32(&mut self, at: usize, value: u32) -> &mut Self {
        self.text(at, &value.to_le_bytes())
    }

    fn directory(&mut self, index: usize, at: usize) -> &mut Self {
        self.u32(OPTIONAL + 112 + 8 * index, address(at))
    }

    fn library(&mut self, record: usize, at: usize, name: &[u8]) -> &mut Self {
        self.u32(record, address(at)).text(at, name)
    }

    fn problems(&self) -> Vec<String> {
        Image::read(&self.0).unwrap().problems()
    }

    #[track_caller]
    fn fails_with(&self, expected: &str) {
        let problems = self.problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains(expected), "{problems:?}");
    }

    /// Jedna úprava správneho programu a hneď jeho kontrola.
    #[track_caller]
    fn changed(edit: impl FnOnce(&mut Self) -> &mut Self, expected: &str) {
        edit(&mut Self::good()).fails_with(expected);
    }
}

fn address(at: usize) -> u32 {
    u32::try_from(at - RAW + VIRTUAL).unwrap()
}

#[test]
fn good_program_passes() {
    let sample = Sample::good();
    assert_eq!(sample.problems(), Vec::<String>::new());
    let image = Image::read(&sample.0).unwrap();
    assert_eq!(image.at_start, ["KERNEL32.dll", "msvcrt.dll"]);
    assert_eq!(image.delayed, ["POWRPROF.dll"]);
    assert_eq!(image.load_config, Some((0x800, 0x0001_0500)));
}

#[test]
fn every_missing_protection_is_found() {
    for (flag, name) in CHARACTERISTICS {
        let mut sample = Sample::good();
        sample.u16(OPTIONAL + 70, 0x4160 & !flag);
        sample.fails_with(name);
    }
    let mut sample = Sample::good();
    sample
        .u16(PE + 22, RELOCATIONS_STRIPPED)
        .fails_with("ASLR by nefungovalo");
}

#[test]
fn wrong_machine_and_subsystem_are_found() {
    Sample::changed(|s| s.u16(PE + 4, 0xaa64), "x64");
    Sample::changed(|s| s.u16(OPTIONAL + 68, 3), "okenný");
}

#[test]
fn library_search_must_be_exactly_system32() {
    for value in [0, 0x0200, 0x0a00, 0x1000] {
        Sample::changed(|s| s.u16(LOAD_CONFIG + 78, value), "System32");
    }
}

#[test]
fn incomplete_control_flow_guard_is_found() {
    for value in [0, GUARD_INSTRUMENTED, GUARD_TABLE] {
        Sample::changed(|s| s.u32(LOAD_CONFIG + 144, value), "GuardFlags");
    }
}

#[test]
fn missing_or_short_load_config_is_found() {
    Sample::changed(|s| s.u32(LOAD_CONFIG, 112), "Load Config");
    let directory = OPTIONAL + 112 + 8 * DIRECTORY_LOAD_CONFIG;
    Sample::changed(|s| s.u32(directory, 0), "Load Config");
}

#[test]
fn visual_c_libraries_are_found_in_both_lists() {
    for name in [
        &b"VCRUNTIME140.dll\0"[..],
        b"vcruntime140_1.dll\0",
        b"MSVCP140.dll\0",
        b"msvcr120.dll\0",
    ] {
        Sample::changed(|s| s.text(NAMES, name), "na čistom Windows chýba");
        Sample::changed(|s| s.text(NAMES + 64, name), "na čistom Windows chýba");
    }
}

#[test]
fn only_known_libraries_may_load_at_start() {
    for name in [
        &b"POWRPROF.dll\0"[..],
        b"comctl32.dll\0",
        b"version.dll\0",
        b"kernel32\0",
        b"kernel32.dll.x\0",
    ] {
        Sample::changed(|s| s.text(NAMES, name), "už pri štarte");
    }
    let mut sample = Sample::good();
    sample.text(NAMES, b"api-ms-win-core-synch-l1-2-0.dll\0");
    sample.text(NAMES + 40, b"shell32.dll\0");
    sample.library(IMPORTS + 20 + 12, NAMES + 40, b"shell32.dll\0");
    assert_eq!(sample.problems(), Vec::<String>::new());
}

#[test]
fn program_without_libraries_is_suspicious() {
    let mut sample = Sample::good();
    sample.u32(OPTIONAL + 112 + 8 * DIRECTORY_IMPORT, 0);
    sample.u32(OPTIONAL + 112 + 8 * DIRECTORY_DELAY_IMPORT, 0);
    sample.fails_with("žiadna knižnica");
}

#[test]
fn other_files_are_errors() {
    assert!(Image::read(b"").is_err());
    assert!(Image::read(b"#!/bin/sh\n").is_err());
    let mut not_pe = Sample::good();
    not_pe.text(PE, b"NE");
    assert!(Image::read(&not_pe.0).is_err());
    let mut bits32 = Sample::good();
    bits32.u16(OPTIONAL, 0x010b);
    assert!(Image::read(&bits32.0).unwrap_err().contains("64-bitový"));
}

#[test]
fn damaged_files_never_panic() {
    let good = Sample::good().0;
    // skrátený súbor
    for length in 0..good.len() {
        let _ = Image::read(&good[..length]);
    }
    // každé číslo v hlavičkách nahradené najväčším možným
    for at in 0..RAW + 0x240 {
        let mut damaged = good.clone();
        damaged[at..at + 4].fill(0xff);
        let _ = Image::read(&damaged);
    }
}
