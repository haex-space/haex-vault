//! A name not every system takes fails alone, and a move keeps its source.

use std::io::ErrorKind;

use tokio_util::sync::CancellationToken;

use crate::files::transfer::local::{prepare, run, Hooks, Job, Outcome, Removal};
use crate::files::transfer::TransferOp;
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
    let totals = prepare(&job, |_| None, |_, _| false).unwrap();
    let outcome = run(
        &job,
        &totals,
        Hooks {
            cancel: &CancellationToken::new(),
            ask: &mut |_| None,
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
    );
    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::InvalidName);
    assert!(target.join("d/ok.txt").exists());
    assert!(!target.join("d/NUL.txt").exists());
    assert!(source.join("NUL.txt").exists() && source.join("ok.txt").exists());
}
