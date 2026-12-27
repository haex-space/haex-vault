//! A key of a storage whose parts are no plain names never leads a download out of its target.

use std::sync::Arc;

use super::tests::{folder, job, run_job, storage};
use crate::files::storage_source::StorageFiles;
use crate::files::test_support::ignores_case;
use crate::files::transfer::local::Outcome;
use crate::files::transfer::remote::Side;
use crate::files::transfer::{ConflictChoice, TransferOp};
use crate::files::FilesErrorCode;
use crate::remote_storage::test_support::{access, FakeStore};
use crate::remote_storage::Protocol;

#[tokio::test(flavor = "multi_thread")]
async fn a_download_stays_below_its_target() {
    let fake = Arc::new(FakeStore::new());
    fake.insert("b", "Fotos/../../entkommen.txt", b"x");
    fake.insert("b", "Fotos/z.txt", b"z");
    let from = storage(&fake, "b");
    let (_dir, root) = folder();
    let target = root.join("a/b");
    std::fs::create_dir_all(&target).unwrap();

    let down = job(
        TransferOp::Copy,
        from,
        &["/Fotos"],
        Side::Device,
        &target.to_string_lossy(),
    );
    let (outcome, _) = run_job(down, Vec::new(), None).await;

    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::InvalidName);
    assert!(target.join("Fotos/z.txt").exists());
    assert!(!root.join("a/b/entkommen.txt").exists());
    assert!(!root.join("a/entkommen.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_does_not_work_everywhere_fails_alone_and_its_source_stays() {
    let fake = Arc::new(FakeStore::new());
    for key in ["Fotos/NUL.txt", "Fotos/a:b.txt", "Fotos/z.txt"] {
        fake.insert("b", key, b"x");
    }
    let from = storage(&fake, "b");
    let (_dir, target) = folder();

    let down = job(
        TransferOp::Move,
        from,
        &["/Fotos"],
        Side::Device,
        &target.to_string_lossy(),
    );
    let (outcome, _) = run_job(down, Vec::new(), None).await;

    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::InvalidName);
    assert!(target.join("Fotos/z.txt").exists());
    assert!(!target.join("Fotos/NUL.txt").exists());
    assert_eq!(fake.keys("b"), ["Fotos/NUL.txt", "Fotos/a:b.txt"]);
}

/// As on the device: the entry there stands for a file system that ignores case.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_never_replaces_another_spelling_of_what_it_wrote() {
    let fake = Arc::new(FakeStore::new());
    fake.insert("b", "Fotos/Foto.jpg", b"erstes");
    fake.insert("b", "Fotos/foto.jpg", b"zweites");
    let from = storage(&fake, "b");
    let (_dir, target) = folder();
    if ignores_case(&target) {
        return;
    }
    std::fs::create_dir_all(target.join("Fotos")).unwrap();
    std::fs::write(target.join("Fotos/foto.jpg"), "da").unwrap();

    let down = job(
        TransferOp::Move,
        from,
        &["/Fotos"],
        Side::Device,
        &target.to_string_lossy(),
    );
    let (outcome, asked) = run_job(down, vec![(ConflictChoice::Replace, true)], None).await;

    assert_eq!(outcome, Outcome::Done);
    assert!(asked.is_empty(), "{asked:?}");
    let read = |name: &str| std::fs::read(target.join("Fotos").join(name)).unwrap();
    assert_eq!(read("Foto.jpg"), b"erstes");
    assert_eq!(read("foto (2).jpg"), b"zweites");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_to_real_folders_never_replaces_another_spelling_of_what_it_wrote() {
    let fake = Arc::new(FakeStore::new());
    let (_dir, real) = folder();
    if ignores_case(&real) {
        return;
    }
    let sources = [real.join("Foto.jpg"), real.join("foto.jpg")];
    std::fs::write(&sources[0], "erstes").unwrap();
    std::fs::write(&sources[1], "zweites").unwrap();
    let sources = sources.map(|path| path.to_string_lossy().into_owned());
    let mut to = access("b");
    to.location.protocol = Protocol::WebDav;
    let to = Side::Storage(Arc::new(StorageFiles::new(fake.clone(), to)));

    let up = job(
        TransferOp::Move,
        Side::Device,
        &[&sources[0], &sources[1]],
        to,
        "/",
    );
    let (outcome, asked) = run_job(up, vec![(ConflictChoice::Replace, true)], None).await;

    assert_eq!(outcome, Outcome::Done);
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!(fake.keys("b"), ["Foto.jpg", "foto (2).jpg"]);
}
