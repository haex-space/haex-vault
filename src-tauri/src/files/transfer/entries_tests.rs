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

#[test]
fn without_hard_links_a_new_file_never_replaces_another() {
    let dir = tempfile::tempdir().unwrap();
    let (part, target) = (dir.path().join("part"), dir.path().join("neu.txt"));
    std::fs::write(&part, "neu").unwrap();
    let rename = |from: &Path, to: &Path| std::fs::rename(from, to);

    std::fs::write(&target, "da").unwrap();
    let error = place_without_links(&part, &target, &rename).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "da");

    std::fs::remove_file(&target).unwrap();
    let refuse = |_: &Path, _: &Path| Err(ErrorKind::PermissionDenied.into());
    place_without_links(&part, &target, &refuse).unwrap_err();
    assert!(!target.exists(), "the name is free again");

    place_without_links(&part, &target, &rename).unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "neu");
    assert!(!part.exists());
}

/// Its opening would wait for a writer that never comes, and hold the transfer with it.
#[cfg(unix)]
#[test]
fn a_fifo_in_the_place_of_a_folder_is_not_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    assert!(made.expect("mkfifo").success());
    let (sender, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        sync_folder(&fifo);
        let _ = sender.send(());
    });
    ended
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("it waits for the other end of the FIFO");
}
