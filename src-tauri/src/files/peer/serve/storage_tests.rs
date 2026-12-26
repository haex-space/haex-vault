//! A contact opens a share of a storage (spec 056 T081, US2 scenario 7): the serving device opens
//! the storage and its encrypted folders, the contact sees plain names and plain text, writes into
//! both at level read and write, and never gets past the share's root.

use std::sync::Arc;

use super::StorageOpener;
use crate::files::encrypted::test_support::{filled, tree, Scene, BUCKET, STORAGE};
use crate::files::peer::contact_tests::{contact_of, files_of, links_of};
use crate::files::peer::contacts;
use crate::files::peer::test_support::{store_card, Device};
use crate::files::peer::wire::FailCode;
use crate::files::share::store::FileShareRow;
use crate::files::share::{FileShareItemKind, FileShareLevel, FileShareSourceState};
use crate::files::storage_source::StorageFiles;
use crate::files::{FilesErrorCode, SourceRef};
use crate::remote_storage::test_support::Op;
use crate::remote_storage::StorageError;
use crate::sync::test_support::Member;

/// The storage of `scene` as the serving device opens it.
fn opener(scene: &Arc<Scene>) -> StorageOpener {
    let scene = Arc::clone(scene);
    Arc::new(move |id: String| {
        let files = scene.files();
        Box::pin(async move {
            assert_eq!(id, STORAGE);
            Ok(files)
        })
    })
}

/// Anna shares `path` of her storage with Ben at `level`; Ben's view of the share.
async fn shared(
    scene: &Arc<Scene>,
    path: &str,
    kind: FileShareItemKind,
    level: FileShareLevel,
) -> (Device, StorageFiles) {
    let anna = Device::serving(Member::genesis(), Some(opener(scene))).await;
    let ben = Device::of(Member::genesis()).await;
    store_card(&anna, &ben).await;
    store_card(&ben, &anna).await;
    let source = SourceRef::Storage {
        storage_id: STORAGE.to_owned(),
    };
    let share = anna.share_of(source, path, kind, "Geteilt");
    anna.grant(&share, ben.member.vault, level);
    let links = links_of(&ben, &anna).await;
    let contact = contact_of(&anna, &ben).await;
    let found = contacts::query(&ben.db, &links, contact)
        .await
        .expect("query");
    let storage_id = found.shares[0].storage_id.clone();
    let (files, _) = files_of(&ben, links, &storage_id).await;
    (anna, files)
}

async fn text(files: &StorageFiles, path: &str) -> String {
    let entry = files.stat(path).await.expect("stat");
    let bytes = files
        .read_start(path, entry.size.unwrap_or(0), 1 << 20)
        .await
        .expect("read");
    String::from_utf8(bytes).expect("text")
}

fn names(entries: &[crate::files::Entry]) -> Vec<String> {
    let mut names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_plain_storage_folder_is_read_and_written_below_its_root_only() {
    let scene = Arc::new(Scene::new());
    scene.fake.insert(BUCKET, "Fotos/a.txt", b"im Speicher");
    scene.fake.insert(BUCKET, "Privat/b.txt", b"nicht geteilt");
    let (_anna, files) = shared(
        &scene,
        "/Fotos",
        FileShareItemKind::Folder,
        FileShareLevel::ReadWrite,
    )
    .await;

    assert_eq!(names(&files.list("/").await.expect("root")), ["a.txt"]);
    assert_eq!(text(&files, "/a.txt").await, "im Speicher");
    assert!(files.list("/../Privat").await.is_err());

    files.create_folder("/", "Neu").await.expect("a folder");
    files
        .store()
        .put(
            files.access(),
            "Neu/c.txt",
            b"von Ben".to_vec(),
            super::soon(),
        )
        .await
        .expect("written");
    assert_eq!(
        scene.fake.object(BUCKET, "Fotos/Neu/c.txt").as_deref(),
        Some(&b"von Ben"[..])
    );
    files
        .rename("/a.txt", "umbenannt.txt")
        .await
        .expect("renamed");
    assert!(scene.fake.object(BUCKET, "Fotos/umbenannt.txt").is_some());
    files
        .delete("/umbenannt.txt", &Default::default(), &mut |_| {})
        .await
        .expect("deleted");
    assert!(scene.fake.object(BUCKET, "Fotos/umbenannt.txt").is_none());
    assert!(scene.fake.object(BUCKET, "Privat/b.txt").is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_encrypted_folder_is_served_as_plain_names_and_text() {
    let scene = Arc::new(filled(&tree(&[("Briefe/a.txt", "geheim"), ("b.txt", "zwei")])).await);
    let (_anna, files) = shared(
        &scene,
        "/Unterlagen",
        FileShareItemKind::Folder,
        FileShareLevel::ReadWrite,
    )
    .await;

    assert_eq!(
        names(&files.list("/").await.expect("root")),
        ["Briefe", "b.txt"]
    );
    assert_eq!(text(&files, "/Briefe/a.txt").await, "geheim");
    // Ben's side holds no key: what reaches it is the plain text.
    assert!(files.scope().is_none());

    files
        .store()
        .put(
            files.access(),
            "Briefe/c.txt",
            b"von Ben".to_vec(),
            super::soon(),
        )
        .await
        .expect("sealed on Anna's device");
    assert_eq!(
        text(&scene.files(), "/Unterlagen/Briefe/c.txt").await,
        "von Ben"
    );
    assert!(
        scene.keys().iter().all(|key| !key.contains("c.txt")),
        "no plain name reaches the bucket"
    );
    files
        .store()
        .put(files.access(), "b.txt", b"neu".to_vec(), super::soon())
        .await
        .expect("the next version");
    assert_eq!(text(&scene.files(), "/Unterlagen/b.txt").await, "neu");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_share_of_a_storage_takes_nothing() {
    let scene = Arc::new(Scene::new());
    scene.fake.insert(BUCKET, "Fotos/a.txt", b"im Speicher");
    let (_anna, files) = shared(
        &scene,
        "/Fotos/a.txt",
        FileShareItemKind::File,
        FileShareLevel::Read,
    )
    .await;
    assert_eq!(names(&files.list("/").await.expect("root")), ["a.txt"]);
    assert_eq!(text(&files, "/a.txt").await, "im Speicher");
    let refused = files
        .create_folder("/", "Neu")
        .await
        .expect_err("read only");
    assert_eq!(refused.code, FilesErrorCode::NoAccess);
    assert_eq!(scene.fake.keys(BUCKET), ["Fotos/a.txt"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_storage_share_root_is_not_a_mutable_target() {
    let scene = Arc::new(Scene::new());
    scene.fake.insert(BUCKET, "Fotos/a.txt", b"im Speicher");
    let share = FileShareRow {
        id: "share".to_owned(),
        vault_device_uuid: "device".to_owned(),
        source: SourceRef::Storage {
            storage_id: STORAGE.to_owned(),
        },
        path: "/Fotos".to_owned(),
        item_kind: FileShareItemKind::Folder,
        name: "Fotos".to_owned(),
        created_at: "2026-10-23T10:00:00.000Z".to_owned(),
        changed_at: "2026-10-23T10:00:00.000Z".to_owned(),
        served_at: None,
        source_state: FileShareSourceState::Ok,
    };
    let target = super::InStorage {
        files: Arc::new(scene.files()),
        at: crate::files::peer::serve::roots::in_storage(&share, "/").expect("root"),
        share,
    };
    assert_eq!(super::delete(&target).await, Err(FailCode::Refused));
    assert_eq!(super::create_folder(&target).await, Err(FailCode::Refused));
    assert_eq!(
        super::move_entry(&target, &target).await,
        Err(FailCode::Refused)
    );
    assert_eq!(scene.fake.keys(BUCKET), ["Fotos/a.txt"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_file_goes_into_an_encrypted_folder_in_parts_and_back_window_by_window() {
    use tokio::io::AsyncReadExt;

    let scene = Arc::new(filled(&tree(&[("b.txt", "zwei")])).await);
    let (_anna, files) = shared(
        &scene,
        "/Unterlagen",
        FileShareItemKind::Folder,
        FileShareLevel::ReadWrite,
    )
    .await;
    let body: Vec<u8> = (0..9 * 1024 * 1024 + 17).map(|i| (i % 251) as u8).collect();
    let mark = scene.fake.calls().len();
    files
        .store()
        .put(files.access(), "gross.bin", body.clone(), super::soon())
        .await
        .expect("sealed in parts");
    let parts = crate::files::encrypted::test_support::since(
        &scene,
        mark,
        &[crate::remote_storage::test_support::Op::UploadPart],
    );
    assert_eq!(parts.len(), 2, "a full part and the last one");

    let mut read = Vec::new();
    files
        .store()
        .get_range(
            files.access(),
            "gross.bin",
            0,
            body.len() as u64,
            super::soon(),
        )
        .await
        .expect("a reader")
        .read_to_end(&mut read)
        .await
        .expect("read");
    assert!(read == body, "the same bytes back");
    let mut tail = Vec::new();
    files
        .store()
        .get_range(
            files.access(),
            "gross.bin",
            8 * 1024 * 1024 - 3,
            10,
            super::soon(),
        )
        .await
        .expect("a range")
        .read_to_end(&mut tail)
        .await
        .expect("read");
    assert_eq!(tail, body[8 * 1024 * 1024 - 3..8 * 1024 * 1024 + 7]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_a_file_of_an_encrypted_folder_is_read_bound_to_its_version() {
    let scene = Arc::new(filled(&tree(&[("b.txt", "geheim")])).await);
    scene.fake.insert(BUCKET, "Offen/a.txt", b"im Speicher");
    let read = |files: Arc<StorageFiles>, key: &'static str, expected: Option<String>| async move {
        files
            .store()
            .read_version(
                files.access(),
                key,
                2,
                u64::MAX,
                expected.as_deref(),
                super::soon(),
            )
            .await
            .map(|read| (read.size, read.len, read.etag))
    };
    let folder = FileShareItemKind::Folder;
    let (_anna, files) = shared(&scene, "/Unterlagen", folder, FileShareLevel::Read).await;
    let files = Arc::new(files);
    let (size, len, mark) = read(files.clone(), "b.txt", None).await.expect("read");
    assert_eq!((size, len), (6, 4));
    assert!(mark.is_some());
    read(files.clone(), "b.txt", mark).await.expect("the same");
    let other = read(files, "b.txt", Some("anders".to_owned())).await;
    assert_eq!(other, Err(StorageError::Conflict));

    // A provider is not asked for a bound read, so there is no mark to go on from.
    let (_anna, files) = shared(&scene, "/Offen", folder, FileShareLevel::Read).await;
    let files = Arc::new(files);
    let (_, _, mark) = read(files.clone(), "a.txt", None).await.expect("read");
    assert_eq!(mark, None);
    let bound = read(files.clone(), "a.txt", Some("x".to_owned())).await;
    assert_eq!(bound, Err(StorageError::Unsupported));

    // The device answers, but its provider does not: that is not a device out of reach.
    for op in [Op::Head, Op::GetRange] {
        scene.fake.fail_once(op, StorageError::Network);
    }
    let gone = read(files, "a.txt", None).await;
    assert_eq!(gone, Err(StorageError::Protocol));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_upload_that_lost_a_part_never_finishes() {
    let scene = Arc::new(Scene::new());
    scene.fake.insert(BUCKET, "Fotos/a.txt", b"im Speicher");
    let (_anna, files) = shared(
        &scene,
        "/Fotos",
        FileShareItemKind::Folder,
        FileShareLevel::ReadWrite,
    )
    .await;
    let (store, access) = (files.store(), files.access());
    let id = store
        .begin_upload(access, "neu.bin", super::soon())
        .await
        .expect("begin");
    store
        .upload_part(access, "neu.bin", &id, 1, b"eins".to_vec(), super::soon())
        .await
        .expect("waits for the next part");
    scene.fake.fail_once(Op::UploadPart, StorageError::Network);
    for _ in 0..2 {
        assert!(
            store
                .upload_part(access, "neu.bin", &id, 2, b"zwei".to_vec(), super::soon())
                .await
                .is_err(),
            "the first try and the retry"
        );
    }
    assert!(store
        .finish_upload(access, "neu.bin", &id, &[], super::soon())
        .await
        .is_err());
    assert_eq!(scene.fake.object(BUCKET, "Fotos/neu.bin"), None);
    assert!(scene.fake.open_uploads().is_empty());
}
