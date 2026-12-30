use std::path::PathBuf;

use super::*;
use crate::files::local::OwnPlaces;
use crate::files::{EntryKind, FilesErrorCode};

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(dir.path()).unwrap();
    (dir, real)
}

fn own() -> OwnPlaces {
    OwnPlaces::default()
}

#[test]
fn a_new_folder_is_created_and_described() {
    let (_dir, real) = folder();
    let entry = create_folder(&real, check_name("Fotos").unwrap(), &own()).unwrap();
    assert_eq!(entry.name, "Fotos");
    assert_eq!(entry.kind, EntryKind::Dir);
    assert!(real.join("Fotos").is_dir());
}

#[test]
fn a_name_that_is_there_is_refused_for_a_new_folder() {
    let (_dir, real) = folder();
    std::fs::write(real.join("Fotos"), "x").unwrap();
    let error = create_folder(&real, check_name("Fotos").unwrap(), &own()).unwrap_err();
    assert_eq!(error.code, FilesErrorCode::Exists);
}

#[test]
fn a_rename_keeps_the_content() {
    let (_dir, real) = folder();
    std::fs::write(real.join("a.txt"), "inhalt").unwrap();
    let entry = rename(&real.join("a.txt"), check_name("b.txt").unwrap(), &own()).unwrap();
    assert_eq!(entry.path, real.join("b.txt").to_string_lossy());
    assert_eq!(
        std::fs::read_to_string(real.join("b.txt")).unwrap(),
        "inhalt"
    );
    assert!(!real.join("a.txt").exists());
}

#[test]
fn a_rename_onto_a_name_that_is_there_is_refused_and_changes_nothing() {
    let (_dir, real) = folder();
    std::fs::write(real.join("a.txt"), "a").unwrap();
    std::fs::write(real.join("b.txt"), "b").unwrap();
    let error = rename(&real.join("a.txt"), check_name("b.txt").unwrap(), &own()).unwrap_err();
    assert_eq!(error.code, FilesErrorCode::Exists);
    assert_eq!(std::fs::read_to_string(real.join("b.txt")).unwrap(), "b");
    assert_eq!(std::fs::read_to_string(real.join("a.txt")).unwrap(), "a");
}

#[test]
fn renaming_to_the_same_name_changes_nothing() {
    let (_dir, real) = folder();
    std::fs::write(real.join("a.txt"), "a").unwrap();
    let entry = rename(&real.join("a.txt"), check_name("a.txt").unwrap(), &own()).unwrap();
    assert_eq!(entry.name, "a.txt");
}

#[test]
fn invalid_names_are_refused() {
    // No writer takes a plain `&str`, so a refused name never reaches one.
    for name in ["", " ", ".", "..", "a/b", "a\0b", &"x".repeat(256)] {
        let error = check_name(name).unwrap_err();
        assert_eq!(error.code, FilesErrorCode::InvalidName, "{name:?}");
    }
}

#[test]
fn names_windows_forbids_are_refused_everywhere() {
    // A folder made here may later be copied to a Windows drive or a storage.
    for name in [
        "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\\b", "ab.", "ab ",
    ] {
        assert!(check_name(name).is_err(), "{name:?}");
    }
    assert!(check_name("Urlaub 2026 (Kopie).jpg").is_ok());
    assert!(check_name(".versteckt").is_ok());
}

#[test]
fn nothing_changes_in_haexs_own_places() {
    let (_dir, real) = folder();
    std::fs::create_dir(real.join("eigen")).unwrap();
    std::fs::write(real.join("eigen/a.txt"), "a").unwrap();
    let own = OwnPlaces::new(vec![real.join("eigen")]);
    let error = create_folder(&real.join("eigen"), check_name("neu").unwrap(), &own).unwrap_err();
    assert_eq!(error.code, FilesErrorCode::HaexOwned);
    let error = rename(
        &real.join("eigen/a.txt"),
        check_name("b.txt").unwrap(),
        &own,
    )
    .unwrap_err();
    assert_eq!(error.code, FilesErrorCode::HaexOwned);
    assert!(real.join("eigen/a.txt").exists());
}

#[test]
fn renaming_a_folder_that_holds_haexs_data_is_refused() {
    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("share/haex-vault")).unwrap();
    let own = OwnPlaces::new(vec![real.join("share/haex-vault")]);
    let error = rename(&real.join("share"), check_name("weg").unwrap(), &own).unwrap_err();
    assert_eq!(error.code, FilesErrorCode::HaexOwned);
    assert!(real.join("share/haex-vault").is_dir());
}

#[test]
fn device_names_of_windows_are_refused_everywhere_but_stored_ones_stay_valid() {
    for name in ["CON", "prn", "Aux.log", "NUL.txt", "com1", "LPT9.tar.gz"] {
        assert!(check_name(name).is_err(), "{name}");
        assert!(check_stored_name(name).is_ok(), "{name}");
    }
    for name in ["CONSOLE.txt", "com0", "COM10.txt", "_nul", "NUL (2).txt"] {
        assert!(check_name(name).is_ok(), "{name}");
    }
}

#[test]
fn a_cleaned_name_passes_the_check() {
    let long = "ä".repeat(300);
    let names = [
        "a<b>:c\"d|e?f*g/h\\i.txt",
        "line\nbreak\t.",
        "  . ",
        "..",
        "NUL..txt",
        "con",
        "x.\u{a0}",
        long.as_str(),
    ];
    for name in names {
        for with in ["_", "-", ""] {
            let cleaned = portable_name(name, with, usize::MAX, usize::MAX);
            assert!(
                cleaned.is_empty() || check_name(&cleaned).is_ok(),
                "{name:?} -> {cleaned:?}"
            );
        }
    }
}

#[test]
fn a_cut_name_stays_in_its_limits_and_is_no_device_name() {
    for name in ["a.txt", "CONa.txt", "ä.txt", "a.b", "NUL", "ää"] {
        for limit in 0..9 {
            for (bytes, chars) in [(limit, usize::MAX), (usize::MAX, limit)] {
                let cut = portable_name(name, "_", bytes, chars);
                assert!(
                    cut.len() <= bytes && cut.chars().count() <= chars,
                    "{name:?} to {limit} -> {cut:?}"
                );
                assert!(
                    cut.is_empty() || check_name(&cut).is_ok(),
                    "{name:?} to {limit} -> {cut:?}"
                );
            }
        }
    }
    assert_eq!(portable_name("CONa.txt", "_", 7, usize::MAX), "_CO.txt");
}
