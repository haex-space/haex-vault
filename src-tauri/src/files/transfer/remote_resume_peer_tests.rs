//! A copy between two devices whose connection ends in the middle (spec 125 US3, FR-017): from an own
//! device and from a contact's share alike, over real connections.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::tests::copy;
use crate::files::peer::client::{PeerLink, PeerLinks};
use crate::files::peer::contact_tests::{files_of, links_of, shared};
use crate::files::peer::store::{peer_access, PeerStore};
use crate::files::peer::test_support::{own_pair, Device, Fixed};
use crate::files::peer::wire::Caller;
use crate::files::share::FileShareLevel;
use crate::files::storage_source::StorageFiles;
use crate::files::transfer::local::{Outcome, WaitNews};
use crate::files::transfer::remote::Side;
use crate::files::FilesErrorCode;
use crate::remote_storage::{ObjectStore, StorageError};

const SOON: &[Duration] = &[Duration::from_millis(50)];
const HALF: u64 = 8 * 1024 * 1024;

fn body() -> Vec<u8> {
    (0..2 * HALF).map(|i| (i % 251) as u8).collect()
}

/// Sets the last change of `path` back, as its mark counts only after a while.
fn settle(path: &Path) {
    let file = std::fs::File::options().write(true).open(path);
    file.expect("open")
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .expect("time");
}

/// Copies `path` of `files` and ends the connection `link` once at half the file, running `meanwhile`
/// then; the outcome, how often it waited, and the copy.
async fn broken_copy(
    files: StorageFiles,
    link: Arc<PeerLink>,
    path: &str,
    meanwhile: impl FnOnce() + Send + 'static,
) -> (Outcome, Vec<WaitNews>, Option<Vec<u8>>) {
    let dir = tempfile::tempdir().expect("dir");
    let news = Arc::new(std::sync::Mutex::new(Vec::new()));
    let told = Arc::clone(&news);
    let mut meanwhile = Some(meanwhile);
    let from = Side::Storage(Arc::new(files));
    let outcome = copy(from, path, dir.path(), SOON, move |seen, _| match seen {
        Ok(progress) if progress.bytes_done >= HALF => {
            if let Some(meanwhile) = meanwhile.take() {
                meanwhile();
                link.close();
            }
        }
        Ok(_) => {}
        Err(news) => told.lock().expect("lock").push(news),
    })
    .await;
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .expect("target")
        .map(|entry| entry.expect("entry").path())
        .collect();
    assert!(names.len() <= 1, "a part file stays: {names:?}");
    let copied = names.first().map(|path| std::fs::read(path).expect("read"));
    let news = news.lock().expect("lock").clone();
    (outcome, news, copied)
}

/// `main`'s file below its root as the linked device sees it, with the open connection.
async fn own_device(main: &Device, linked: &Device) -> (StorageFiles, Arc<PeerLink>) {
    let target = format!("peer:{}", main.uuid);
    let links = Arc::new(links_of(linked, main).await);
    let link = links.link(&target).await.expect("link");
    let store = PeerStore::new(links, Caller::User);
    let files = StorageFiles::new(Arc::new(store), peer_access(&target, None));
    (files, link)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_from_an_own_device_goes_on_after_a_break() {
    let (main, linked) = own_pair().await;
    let film = main.write("film.mp4", &body());
    settle(&film);
    let (files, link) = own_device(&main, &linked).await;
    let path = film.to_string_lossy().into_owned();
    let (outcome, news, copied) = broken_copy(files, link, &path, || {}).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(copied == Some(body()), "the same bytes");
    assert_eq!(news, [WaitNews::Waiting, WaitNews::Running], "no restart");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_from_a_share_goes_on_after_a_break() {
    let (anna, ben, links, storage_id) = shared(FileShareLevel::Read).await;
    settle(&anna.write("Fotos/film.mp4", &body()));
    let link = links.link(&storage_id).await.expect("link");
    let (files, _) = files_of(&ben, links, &storage_id).await;
    let (outcome, news, copied) = broken_copy(files, link, "/film.mp4", || {}).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(copied == Some(body()), "the same bytes");
    assert_eq!(news, [WaitNews::Waiting, WaitNews::Running], "no restart");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_changed_during_the_break_ends_the_copy() {
    let (main, linked) = own_pair().await;
    let film = main.write("film.mp4", &body());
    settle(&film);
    let (files, link) = own_device(&main, &linked).await;
    let path = film.to_string_lossy().into_owned();
    let change = move || std::fs::write(&film, vec![1; 2 * HALF as usize]).expect("change");
    let (outcome, _, copied) = broken_copy(files, link, &path, change).await;
    let Outcome::Failed(error) = outcome else {
        panic!("a mix of two versions: {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::Conflict);
    assert_eq!(copied, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_right_taken_away_during_the_break_ends_the_copy() {
    let (anna, ben, links, storage_id) = shared(FileShareLevel::Read).await;
    settle(&anna.write("Fotos/film.mp4", &body()));
    let link = links.link(&storage_id).await.expect("link");
    let (files, _) = files_of(&ben, links, &storage_id).await;
    let share = files.access().location.bucket.clone();
    let vault = ben.member.vault;
    let anna = Arc::new(anna);
    let serving = Arc::clone(&anna);
    let revoke = move || serving.revoke(&share, vault);
    let (outcome, _, copied) = broken_copy(files, link, "/film.mp4", revoke).await;
    let Outcome::Failed(error) = outcome else {
        panic!("read on without a right: {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::NoAccess);
    assert_eq!(copied, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_older_device_is_never_asked_for_a_bound_read() {
    let (main, linked) = own_pair().await;
    let note = main.write("notiz.txt", b"hallo");
    let mut link = linked.link_to(&main).await.expect("link");
    link.features = 0;
    let store = PeerStore::new(Arc::new(Fixed(Arc::new(link))), Caller::User);
    let access = peer_access("peer:x", None);
    let key = note.to_string_lossy().trim_start_matches('/').to_owned();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let bound = store
        .read_version(&access, &key, 0, 5, None, deadline)
        .await;
    assert_eq!(bound.err(), Some(StorageError::Unsupported));
    let head = store.head(&access, &key, deadline).await.expect("head");
    assert_eq!(head.size, 5, "the connection is still good");
}
