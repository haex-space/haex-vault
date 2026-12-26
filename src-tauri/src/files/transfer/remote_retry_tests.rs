//! A move that goes on after a break, files that appear while a move runs, and the last check of a
//! file leaving an encrypted folder.

use std::sync::Arc;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use super::tests::{folder, job, storage};
use super::{prepare_remote, run_remote, Side};
use crate::files::encrypted::format::sidecar::SidecarKind;
use crate::files::encrypted::ops::file_at;
use crate::files::encrypted::route::{open, route, Route};
use crate::files::encrypted::test_support::{filled, transfer, tree, BUCKET};
use crate::files::storage_source::StorageFiles;
use crate::files::transfer::local::{Hooks, Outcome, Removal};
use crate::files::transfer::TransferOp;
use crate::files::FilesErrorCode;
use crate::remote_storage::test_support::{FakeStore, Op};
use crate::remote_storage::StorageError;

fn side(files: StorageFiles) -> Side {
    Side::Storage(Arc::new(files))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retried_move_passes_over_what_the_first_try_moved() {
    let (_dir, real) = folder();
    let sources: Vec<String> = ["a.txt", "b.txt"]
        .iter()
        .map(|name| {
            std::fs::write(real.join(name), name).unwrap();
            real.join(name).to_string_lossy().into_owned()
        })
        .collect();
    let fake = Arc::new(FakeStore::new());
    let to = storage(&fake, "b");
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let job = job(TransferOp::Move, Side::Device, &sources, to, "/");

    tokio::task::spawn_blocking(move || {
        let handle = Handle::current();
        let plan = prepare_remote(&job, &handle, |_| None).unwrap();
        let cancel = CancellationToken::new();
        let run = |progress: &mut dyn FnMut()| {
            run_remote(
                &job,
                &plan,
                &handle,
                &[Duration::ZERO; 3],
                Hooks {
                    cancel: &cancel,
                    ask: &mut |name| panic!("asked about {name}"),
                    progress: &mut |_| progress(),
                    removal: Removal::Permanent,
                    rename: &|from, to| std::fs::rename(from, to),
                    waiting: None,
                },
            )
        };
        // The first file goes, the second is refused.
        let first = run(&mut || fake.fail(Op::Put, StorageError::AccessDenied));
        assert!(matches!(first, Outcome::Failed(_)), "{first:?}");
        fake.heal(Op::Put);
        assert_eq!(run(&mut || {}), Outcome::Done);
        assert_eq!(fake.keys("b"), ["a.txt", "b.txt"]);
    })
    .await
    .unwrap();
    assert!(std::fs::read_dir(&real).unwrap().next().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_folder_stays_when_another_device_added_a_file_meanwhile() {
    let scene = filled(&tree(&[("a.txt", "a")])).await;
    let (_dir, real) = folder();
    std::fs::write(real.join("neu.txt"), "neu").unwrap();
    let added = real.join("neu.txt").to_string_lossy().into_owned();
    let (_target, target) = folder();
    let job = job(
        TransferOp::Move,
        side(scene.files()),
        &["/Unterlagen"],
        Side::Device,
        &target.to_string_lossy(),
    );
    let (job, plan) = tokio::task::spawn_blocking(move || {
        let plan = prepare_remote(&job, &Handle::current(), |_| None).unwrap();
        (job, plan)
    })
    .await
    .unwrap();
    let copied = transfer(
        TransferOp::Copy,
        Side::Device,
        &[added],
        side(scene.fresh_files()),
        "/Unterlagen",
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(copied, Outcome::Done);

    let moved = tokio::task::spawn_blocking(move || {
        run_remote(
            &job,
            &plan,
            &Handle::current(),
            &[Duration::ZERO; 3],
            Hooks {
                cancel: &CancellationToken::new(),
                ask: &mut |_| None,
                progress: &mut |_| {},
                removal: Removal::Permanent,
                rename: &|from, to| std::fs::rename(from, to),
                waiting: None,
            },
        )
    })
    .await
    .unwrap();

    assert_eq!(moved, Outcome::Done);
    let other = scene.fresh_files();
    let left = other.list("/Unterlagen").await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name, "neu.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_another_sha256_is_not_uploaded_out_of_its_encrypted_folder() {
    let scene = filled(&tree(&[("notiz.txt", "echt")])).await;
    scene.fake.insert(BUCKET, "Offen/", b"");
    // A sidecar with another SHA-256 (sealed with the folder key, as only a writer can).
    let files = scene.files();
    let Route::Encrypted(at) = route(&files, "/Unterlagen/notiz.txt").await.unwrap() else {
        panic!("encrypted");
    };
    let open_folder = open(&files, &at).await.unwrap();
    let mut version = file_at(&files, &at).await.unwrap().1;
    if let SidecarKind::File(facts) = &mut version.sidecar.kind {
        facts.sha256 = [0; 32];
    }
    let body = open_folder.seal(&version.sid, &version.sidecar).unwrap();
    scene
        .fake
        .insert(BUCKET, &open_folder.sidecar_key(&version.sid), &body);

    let outcome = transfer(
        TransferOp::Copy,
        side(scene.fresh_files()),
        &["/Unterlagen/notiz.txt".to_owned()],
        side(scene.files()),
        "/Offen",
        None,
        None,
    )
    .await
    .unwrap();

    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::Damaged);
    assert!(!scene.keys().contains(&"Offen/notiz.txt".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_folder_stays_when_it_holds_a_file_that_is_no_entry() {
    let scene = filled(&tree(&[("a.txt", "a")])).await;
    let head = scene.keys().into_iter().find(|key| key.ends_with("/h"));
    let head = head.expect("a head");
    let foreign = format!("{}fremd.txt", &head[..head.len() - 1]);
    scene.fake.insert(BUCKET, &foreign, b"fremd");
    let (_target, target) = folder();

    let moved = transfer(
        TransferOp::Move,
        side(scene.fresh_files()),
        &["/Unterlagen".to_owned()],
        Side::Device,
        &target.to_string_lossy(),
        None,
        None,
    )
    .await
    .unwrap();

    assert_eq!(moved, Outcome::Done);
    assert!(scene.keys().contains(&foreign));
}
