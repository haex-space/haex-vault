//! Conflict copy names (FR-012): extension split, dotfiles, folders, a counter when taken.

use super::*;

const NONE: &dyn Fn(&str) -> bool = &|_| false;

#[test]
fn the_name_keeps_folder_and_extension() {
    assert_eq!(
        conflict_path("Fotos/a.jpg", "Laptop", "2026-10-27", NONE),
        "Fotos/a (Konflikt Laptop 2026-10-27).jpg"
    );
    assert_eq!(
        conflict_path("archiv.tar.gz", "Laptop", "2026-10-27", NONE),
        "archiv.tar (Konflikt Laptop 2026-10-27).gz"
    );
    assert_eq!(
        conflict_path(".haex-ignore", "Laptop", "2026-10-27", NONE),
        ".haex-ignore (Konflikt Laptop 2026-10-27)"
    );
    assert_eq!(
        conflict_path("notiz", "Lap/top", "2026-10-27", NONE),
        "notiz (Konflikt Lap-top 2026-10-27)"
    );
}

#[test]
fn a_taken_name_gets_a_number() {
    let taken = |path: &str| path == "a (Konflikt L 2026-10-27).txt";
    assert_eq!(
        conflict_path("a.txt", "L", "2026-10-27", &taken),
        "a (Konflikt L 2026-10-27 2).txt"
    );
}

#[test]
fn a_device_name_with_characters_a_name_must_not_hold_is_made_safe() {
    let path = conflict_path("a.txt", "PC: Büro <neu>?*|\"\n", "2026-10-27", NONE);
    let name = path.as_str();
    assert_eq!(name, "a (Konflikt PC- Büro -neu------ 2026-10-27).txt");
    crate::files::local::edit::check_name(name).unwrap();
}

#[test]
fn a_long_name_or_device_name_is_cut_to_what_file_systems_take() {
    let long_device = "Gerät".repeat(60);
    let stem = "ä".repeat(120);
    for (path, device) in [
        (format!("Fotos/{stem}.jpg"), "Laptop"),
        ("a.txt".to_owned(), long_device.as_str()),
        (format!("{stem}.{}", "x".repeat(10)), long_device.as_str()),
        (format!("x.{}", "y".repeat(250)), "Laptop"),
    ] {
        let taken = |candidate: &str| candidate.ends_with("2026-10-27).jpg");
        let made = conflict_path(&path, device, "2026-10-27", &taken);
        let name = made.rsplit('/').next().unwrap();
        crate::files::local::edit::check_name(name).unwrap_or_else(|error| {
            panic!("{name:?} ({} bytes): {error:?}", name.len());
        });
        assert!(name.contains("(Konflikt "), "{name}");
    }
}
