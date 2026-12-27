//! Path helpers of a place.

use super::*;
use crate::files::local::edit::check_name;

#[test]
fn split_names_the_folder_and_the_name() {
    assert_eq!(split("a/b/c.txt"), ("a/b", "c.txt"));
    assert_eq!(split("c.txt"), ("", "c.txt"));
}

#[test]
fn trash_keeps_the_path_below_the_run() {
    assert_eq!(trash_path("run1", "a/b.txt"), ".haex-trash/run1/a/b.txt");
}

#[test]
fn names_the_trash_has_to_clean_stay_apart() {
    let long = format!("{}:.txt", "\u{e4}".repeat(124));
    let names = [
        "a:b.txt", "a_b.txt", "a?b.txt", "NUL.txt", "...", "..", " ", &long,
    ];
    let paths: Vec<String> = names.iter().map(|name| trash_path("run1", name)).collect();
    for (at, path) in paths.iter().enumerate() {
        let name = split(path).1;
        assert!(check_name(name).is_ok(), "{:?} -> {name:?}", names[at]);
        assert!(!paths[..at].contains(path), "{path} twice");
    }
    assert_eq!(paths[1], ".haex-trash/run1/a_b.txt");
    assert!(paths[0].starts_with(".haex-trash/run1/a_b-") && paths[0].ends_with(".txt"));
}
