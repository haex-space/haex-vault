//! A name not every system takes fails alone, and a move keeps its source.

use std::io::ErrorKind;

use tokio_util::sync::CancellationToken;

use crate::files::transfer::entries::Written;
use crate::files::transfer::local::{prepare, run_keeping, Hooks, Job, Outcome, Removal};
use crate::files::transfer::{ConflictChoice, TransferOp};
use crate::files::FilesErrorCode;

#[test]
fn a_move_across_file_systems_keeps_the_source_of_a_refused_file() {
    let dir = tempfile::tempdir().unwrap();
    let (source, target) = (dir.path().join("src/d"), dir.path().join("dst"));
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(source.join("NUL.txt"), "n").unwrap();
    std::fs::write(source.join("ok.txt"), "o").unwrap();
    let job = Job {
        op: TransferOp::Move,
        sources: vec![source.clone()],
        target: Some(target.clone()),
    };
    let error = refused(&job, &Written::default());
    assert_eq!(error, FilesErrorCode::InvalidName);
    assert!(target.join("d/ok.txt").exists());
    assert!(!target.join("d/NUL.txt").exists());
    assert!(source.join("NUL.txt").exists() && source.join("ok.txt").exists());
}

/// Runs `job`, answering "replace", on a file system boundary; returns what it failed with.
fn refused(job: &Job, written: &Written) -> FilesErrorCode {
    let totals = prepare(job, |_| None, |_, _| false).expect("prepare the copy");
    let outcome = run_keeping(
        job,
        &totals,
        Hooks {
            cancel: &CancellationToken::new(),
            ask: &mut |_| Some((ConflictChoice::Replace, false)),
            progress: &mut |_| {},
            removal: Removal::Permanent,
            // A folder does not rename across file systems.
            rename: &|from, to| {
                if from.is_dir() {
                    Err(ErrorKind::CrossesDevices.into())
                } else {
                    std::fs::rename(from, to)
                }
            },
            waiting: None,
        },
        written,
    );
    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    error.code
}

#[test]
fn a_folder_with_a_refused_file_never_replaces_what_was_there() {
    for op in [TransferOp::Copy, TransferOp::Move] {
        let dir = tempfile::tempdir().unwrap();
        let (source, target) = (dir.path().join("src/d"), dir.path().join("dst"));
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(source.join("NUL.txt"), "n").unwrap();
        std::fs::write(source.join("ok.txt"), "o").unwrap();
        std::fs::write(target.join("d"), "alt").unwrap();
        let job = Job {
            op,
            sources: vec![source.clone()],
            target: Some(target.clone()),
        };

        let written = Written::default();
        assert_eq!(refused(&job, &written), FilesErrorCode::InvalidName);
        // What went again does not count as written, also under another spelling.
        assert!(!written.holds(&target.join("D").to_string_lossy()));

        assert_eq!(std::fs::read_to_string(target.join("d")).unwrap(), "alt");
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
        assert!(source.join("NUL.txt").exists() && source.join("ok.txt").exists());
    }
}
