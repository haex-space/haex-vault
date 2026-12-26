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
