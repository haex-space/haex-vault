//! Replacing and retrying with a stand-in for the file system's rename (FR-020): a failure keeps
//! what was there.

use std::cell::RefCell;
use std::path::Path;

use tokio_util::sync::CancellationToken;

use super::tests::{folder, job, names};
use super::*;
use crate::files::test_support::ignores_case;

/// Runs `job` with no question answered and `rename` standing in for the file system.
fn run_renaming(
    job: &Job,
    answer: Option<ConflictChoice>,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> (Outcome, Vec<String>) {
    let asked = RefCell::new(Vec::new());
    let cancel = CancellationToken::new();
    let outcome = run(
        job,
        &Totals::default(),
        Hooks {
            cancel: &cancel,
            ask: &mut |name| {
                asked.borrow_mut().push(name.to_owned());
                answer.map(|choice| (choice, false))
            },
            progress: &mut |_| {},
            removal: Removal::Permanent,
            rename,
            waiting: None,
        },
    );
    (outcome, asked.into_inner())
}

#[test]
fn a_failed_replacing_move_keeps_the_old_target() {
    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("von")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    std::fs::write(real.join("von/a.txt"), "neu").unwrap();
    std::fs::write(real.join("nach/a.txt"), "alt").unwrap();
    let job = job(
        TransferOp::Move,
        &[real.join("von/a.txt")],
        Some(&real.join("nach")),
    );

    let (outcome, _) = run_renaming(&job, Some(ConflictChoice::Replace), &|_, _| {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    });

    assert!(matches!(outcome, Outcome::Failed(_)));
    assert_eq!(
        std::fs::read_to_string(real.join("nach/a.txt")).unwrap(),
        "alt"
    );
    assert_eq!(names(&real.join("nach")), ["a.txt"]);
    assert_eq!(
        std::fs::read_to_string(real.join("von/a.txt")).unwrap(),
        "neu"
    );
}

#[test]
fn a_replacing_copy_of_a_folder_that_fails_keeps_the_old_folder() {
    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("von/Fotos")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    std::fs::write(real.join("von/Fotos/neu.jpg"), "neu").unwrap();
    // A file against a folder asks; the old one is a file.
    std::fs::write(real.join("nach/Fotos"), "alt").unwrap();
    let job = job(
        TransferOp::Copy,
        &[real.join("von/Fotos")],
        Some(&real.join("nach")),
    );

    let (outcome, _) = run_renaming(&job, Some(ConflictChoice::Replace), &|_, _| {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    });

    assert!(matches!(outcome, Outcome::Failed(_)));
    assert_eq!(
        std::fs::read_to_string(real.join("nach/Fotos")).unwrap(),
        "alt"
    );
    assert_eq!(names(&real.join("nach")), ["Fotos"]);
}

#[test]
fn a_retried_move_passes_over_what_the_first_try_moved() {
    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("von")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    // The first try moved a.txt, then failed on b.txt.
    std::fs::write(real.join("nach/a.txt"), "a").unwrap();
    std::fs::write(real.join("von/b.txt"), "b").unwrap();
    let job = job(
        TransferOp::Move,
        &[real.join("von/a.txt"), real.join("von/b.txt")],
        Some(&real.join("nach")),
    );

    let (outcome, asked) = run_renaming(&job, Some(ConflictChoice::Replace), &|from, to| {
        std::fs::rename(from, to)
    });

    assert_eq!(outcome, Outcome::Done);
    assert!(asked.is_empty(), "nothing to ask: {asked:?}");
    assert_eq!(
        std::fs::read_to_string(real.join("nach/a.txt")).unwrap(),
        "a"
    );
    assert_eq!(
        std::fs::read_to_string(real.join("nach/b.txt")).unwrap(),
        "b"
    );
}

#[cfg(unix)]
#[test]
fn a_replacing_move_whose_source_does_not_go_keeps_the_new_target() {
    use std::os::unix::fs::PermissionsExt;

    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("von/Fotos/fest")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    std::fs::write(real.join("von/Fotos/fest/neu.jpg"), "neu").unwrap();
    std::fs::write(real.join("nach/Fotos"), "alt").unwrap();
    // Nothing can be removed from a folder that is read-only.
    let fest = real.join("von/Fotos/fest");
    std::fs::set_permissions(&fest, std::fs::Permissions::from_mode(0o500)).unwrap();
    let job = job(
        TransferOp::Move,
        &[real.join("von/Fotos")],
        Some(&real.join("nach")),
    );

    let (outcome, _) = run_renaming(&job, Some(ConflictChoice::Replace), &|from, to| {
        // The move crosses file systems; only the part files of the copy are renamed.
        if from.to_string_lossy().contains(".haex-part-") {
            std::fs::rename(from, to)
        } else {
            Err(std::io::Error::from(std::io::ErrorKind::CrossesDevices))
        }
    });
    std::fs::set_permissions(&fest, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    assert_eq!(
        std::fs::read_to_string(real.join("nach/Fotos/fest/neu.jpg")).unwrap(),
        "neu"
    );
    assert_eq!(names(&real.join("nach")), ["Fotos"]);
}

/// A file system that ignores case reports `foto.jpg` as taken by the `Foto.jpg` moved just before;
/// here an entry of that name stands for it.
#[test]
fn replace_for_all_never_takes_another_spelling_of_what_the_move_wrote() {
    let (_dir, real) = folder();
    if ignores_case(&real) {
        return;
    }
    std::fs::create_dir_all(real.join("von")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    std::fs::write(real.join("von/Foto.jpg"), "erstes").unwrap();
    std::fs::write(real.join("von/foto.jpg"), "zweites").unwrap();
    std::fs::write(real.join("nach/foto.jpg"), "da").unwrap();
    let job = job(
        TransferOp::Move,
        &[real.join("von/Foto.jpg"), real.join("von/foto.jpg")],
        Some(&real.join("nach")),
    );

    let (outcome, asked) = run_renaming(&job, Some(ConflictChoice::Replace), &|from, to| {
        std::fs::rename(from, to)
    });

    assert_eq!(outcome, Outcome::Done);
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(
        names(&real.join("nach")),
        ["Foto.jpg", "foto (2).jpg", "foto.jpg"]
    );
    assert_eq!(
        std::fs::read_to_string(real.join("nach/foto (2).jpg")).unwrap(),
        "zweites"
    );
}

#[test]
fn a_retried_copy_asks_about_what_the_first_try_wrote() {
    let (_dir, real) = folder();
    std::fs::create_dir_all(real.join("von")).unwrap();
    std::fs::create_dir_all(real.join("nach")).unwrap();
    std::fs::write(real.join("von/a.txt"), "a").unwrap();
    let job = job(
        TransferOp::Copy,
        &[real.join("von/a.txt")],
        Some(&real.join("nach")),
    );
    let written = Written::default();
    let cancel = CancellationToken::new();
    let mut asked = 0;

    for _ in 0..2 {
        let outcome = run_keeping(
            &job,
            &Totals::default(),
            Hooks {
                cancel: &cancel,
                ask: &mut |_| {
                    asked += 1;
                    Some((ConflictChoice::Replace, false))
                },
                progress: &mut |_| {},
                removal: Removal::Permanent,
                rename: &|from, to| std::fs::rename(from, to),
                waiting: None,
            },
            &written,
        );
        assert_eq!(outcome, Outcome::Done);
    }

    assert_eq!(asked, 1);
    assert_eq!(names(&real.join("nach")), ["a.txt"]);
}
