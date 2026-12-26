use super::*;

#[test]
fn free_names_count_up_before_the_extension() {
    let dir = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::write(real.join("x (2).txt"), "").unwrap();
    assert_eq!(free_name(&real, "x.txt"), real.join("x (3).txt"));
    assert_eq!(free_name(&real, "Ordner"), real.join("Ordner (2)"));
    assert_eq!(free_name(&real, ".bashrc"), real.join(".bashrc (2)"));
    assert_eq!(free_name(&real, "a.tar.gz"), real.join("a.tar (2).gz"));
}

#[test]
fn written_paths_are_known_under_every_spelling() {
    let written = Written::default();
    written.add("/ziel/Fotos/Stra\u{df}e");
    assert!(written.holds("/ziel/fotos/STRASSE"));
    assert!(written.holds("/ziel/fotos/strasse/a.jpg"), "below it");
    assert!(written.holds("/ziel/FOTOS"), "it holds one");
    assert!(!written.holds("/ziel/Fotos/alt.jpg"));
    assert!(!written.holds("/ziel/Fotos/Stra\u{df}e"), "as written");
    assert!(!written.holds("/ziel/Fotos"), "as written");
}
