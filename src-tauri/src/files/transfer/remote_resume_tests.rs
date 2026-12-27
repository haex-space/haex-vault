//! A copy whose source device breaks off (spec 125 US3, research R6, R7): every row of the table of
//! answers, with a source that breaks at given bytes and waits that take no time.

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, ReadBuf};
use tokio_util::sync::CancellationToken;

use crate::files::storage_source::StorageFiles;
use crate::files::transfer::local::{Hooks, Outcome, Removal, WaitNews, Waiting};
use crate::files::transfer::remote::{prepare_remote, run_remote, RemoteJob, Side};
use crate::files::transfer::{ConflictChoice, TransferOp, TransferProgress};
use crate::files::FilesErrorCode;
use crate::remote_storage::test_support::{access, FakeStore, Op};
use crate::remote_storage::{Protocol, StorageError, VersionedRead};

pub(in super::super) const NOW: &[Duration] = &[Duration::ZERO];
pub(in super::super) const BUCKET: &str = "b";
pub(in super::super) const NAME: &str = "film.mp4";

/// What the source does with the next request.
#[derive(Clone, Copy)]
pub(in super::super) enum Step {
    /// Gives so many bytes, then the connection breaks.
    Break(usize),
    Fail(StorageError),
}
pub(in super::super) use Step::{Break, Fail};

struct Broken;

impl AsyncRead for Broken {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        _: &mut ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()))
    }
}

pub(in super::super) type Asked = Arc<Mutex<Vec<(u64, Option<String>)>>>;

/// Another device with `body` as its file, whose reads carry `mark` and follow `steps`, then work.
pub(in super::super) fn source(
    body: &[u8],
    mark: Option<&str>,
    steps: &[Step],
) -> (Arc<FakeStore>, Asked) {
    let fake = Arc::new(FakeStore::new());
    fake.insert(BUCKET, NAME, body);
    let asked = Asked::default();
    let noted = Arc::clone(&asked);
    let (body, mark) = (body.to_vec(), mark.map(str::to_owned));
    let mut steps: VecDeque<Step> = steps.iter().copied().collect();
    let answer = move |_: &str, start: u64, expected: Option<&str>| {
        let noting = (start, expected.map(str::to_owned));
        noted.lock().expect("lock").push(noting);
        let rest = body[start as usize..].to_vec();
        let reader: Box<dyn AsyncRead + Send + Unpin> = match steps.pop_front() {
            Some(Fail(error)) => return Err(error),
            Some(Break(at)) => Box::new(Cursor::new(rest[..at].to_vec()).chain(Broken)),
            None => Box::new(Cursor::new(rest)),
        };
        Ok(VersionedRead {
            size: body.len() as u64,
            len: body.len() as u64 - start,
            etag: mark.clone(),
            reader,
        })
    };
    *fake.versions.lock().expect("lock") = Some(Box::new(answer));
    (fake, asked)
}

pub(in super::super) fn body() -> Vec<u8> {
    (0..1_000_000u32).map(|i| (i % 251) as u8).collect()
}

pub(in super::super) fn device(fake: &Arc<FakeStore>) -> Side {
    let mut access = access(BUCKET);
    access.location.protocol = Protocol::Peer;
    Side::Storage(Arc::new(StorageFiles::new(fake.clone(), access)))
}

/// Copies `path` of `from` into `target` as a transfer of the window, with `waits`; `watch` sees
/// what the window is told and may cancel.
pub(super) async fn copy(
    from: Side,
    path: &str,
    target: &Path,
    waits: &'static [Duration],
    watch: impl FnMut(Result<TransferProgress, WaitNews>, &CancellationToken) + Send + 'static,
) -> Outcome {
    copy_answering(from, path, target, waits, None, watch).await
}

/// [`copy`], with `answer` to every question about a taken name; without one it must not ask.
async fn copy_answering(
    from: Side,
    path: &str,
    target: &Path,
    waits: &'static [Duration],
    answer: Option<ConflictChoice>,
    mut watch: impl FnMut(Result<TransferProgress, WaitNews>, &CancellationToken) + Send + 'static,
) -> Outcome {
    let job = RemoteJob {
        op: TransferOp::Copy,
        from,
        sources: vec![path.to_owned()],
        to: Side::Device,
        target: target.to_string_lossy().into_owned(),
        known_free: false,
    };
    tokio::task::spawn_blocking(move || {
        let handle = tokio::runtime::Handle::current();
        let plan = prepare_remote(&job, &handle, |_| None).expect("prepare");
        let cancel = CancellationToken::new();
        let watch = std::cell::RefCell::new(&mut watch);
        let hooks = Hooks {
            cancel: &cancel,
            ask: &mut |name| match answer {
                Some(choice) => Some((choice, false)),
                None => panic!("asked about {name}"),
            },
            progress: &mut |progress| (watch.borrow_mut())(Ok(progress), &cancel),
            removal: Removal::Permanent,
            rename: &|from, to| std::fs::rename(from, to),
            waiting: Some(Waiting {
                tell: &mut |news| (watch.borrow_mut())(Err(news), &cancel),
                waits,
            }),
        };
        run_remote(&job, &plan, &handle, &[], hooks)
    })
    .await
    .expect("join")
}

/// Copies the file of `fake`; the outcome, what the window was told, and what lies at the target.
async fn run(fake: &Arc<FakeStore>) -> (Outcome, Vec<WaitNews>, Vec<(String, Vec<u8>)>) {
    let dir = tempfile::tempdir().expect("dir");
    let news = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&news);
    let path = format!("/{NAME}");
    let outcome = copy(device(fake), &path, dir.path(), NOW, move |seen, _| {
        if let Err(news) = seen {
            told.lock().expect("lock").push(news);
        }
    })
    .await;
    let news = news.lock().expect("lock").clone();
    (outcome, news, left(dir.path()))
}

pub(in super::super) fn left(dir: &Path) -> Vec<(String, Vec<u8>)> {
    std::fs::read_dir(dir)
        .expect("target")
        .map(|entry| {
            let entry = entry.expect("entry");
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).expect("read"),
            )
        })
        .collect()
}

pub(in super::super) fn code(outcome: Outcome) -> FilesErrorCode {
    match outcome {
        Outcome::Failed(error) => error.code,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn three_breaks_give_the_right_bytes_and_read_none_twice() {
    let steps = [Break(300_000), Break(1), Break(400_000)];
    let (fake, asked) = source(&body(), Some("v1"), &steps);
    let (outcome, news, left) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(left == [(NAME.to_owned(), body())], "the bytes in order");
    let v1 = || Some("v1".to_owned());
    assert_eq!(
        *asked.lock().unwrap(),
        [(0, None), (300_000, v1()), (300_001, v1()), (700_001, v1())],
        "each new request starts at the byte the last one stopped at (FR-015)"
    );
    assert_eq!(
        news,
        [WaitNews::Waiting, WaitNews::Running].repeat(3),
        "the window sees every wait"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_out_of_reach_is_waited_for() {
    let steps = [
        Break(10),
        Fail(StorageError::Network),
        Fail(StorageError::TimedOut),
        Fail(StorageError::MissingRight),
        Fail(StorageError::Network),
        Fail(StorageError::MissingRight),
    ];
    let (fake, _) = source(&body(), Some("v1"), &steps);
    let (outcome, news, left) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done, "one refusal at a time is no answer");
    assert!(left == [(NAME.to_owned(), body())]);
    assert_eq!(news, [WaitNews::Waiting, WaitNews::Running], "one wait");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_final_answer_ends_the_copy_and_leaves_nothing() {
    let refused = Fail(StorageError::MissingRight);
    for (steps, expected) in [
        (vec![Break(10), refused, refused], FilesErrorCode::NoAccess),
        (
            vec![Break(10), Fail(StorageError::NotFound)],
            FilesErrorCode::NotFound,
        ),
        (
            vec![Break(10), Fail(StorageError::Conflict)],
            FilesErrorCode::Conflict,
        ),
    ] {
        let (fake, _) = source(&body(), Some("v1"), &steps);
        let (outcome, _, left) = run(&fake).await;
        assert_eq!(code(outcome), expected);
        assert!(left.is_empty(), "{expected:?} leaves a file (FR-014)");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_without_a_mark_starts_again_from_zero() {
    let (fake, asked) = source(&body(), None, &[Break(600_000)]);
    let (outcome, news, left) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(left == [(NAME.to_owned(), body())], "nothing of the start");
    assert_eq!(*asked.lock().unwrap(), [(0, None), (0, None)]);
    assert!(news.contains(&WaitNews::Restarted), "{news:?} (FR-013)");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_lost_the_bound_read_starts_again_from_zero() {
    let steps = [Break(10), Fail(StorageError::Unsupported)];
    let (fake, asked) = source(&body(), Some("v1"), &steps);
    let (outcome, news, left) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(left == [(NAME.to_owned(), body())]);
    assert_eq!(asked.lock().unwrap().last(), Some(&(0, None)));
    assert!(news.contains(&WaitNews::Restarted), "{news:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_device_is_read_as_before() {
    let fake = Arc::new(FakeStore::new());
    fake.insert(BUCKET, NAME, &body());
    fake.fail_once(Op::GetRange, StorageError::Network);
    let (outcome, news, left) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done);
    assert!(left == [(NAME.to_owned(), body())]);
    assert_eq!(news, [WaitNews::Waiting, WaitNews::Running]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_device_gives_the_whole_file_that_grew_during_the_break() {
    let fake = Arc::new(FakeStore::new());
    fake.insert(BUCKET, NAME, b"vier");
    fake.fail_once(Op::GetRange, StorageError::Network);
    let dir = tempfile::tempdir().expect("dir");
    let grows = Arc::clone(&fake);
    let path = format!("/{NAME}");
    let outcome = copy(device(&fake), &path, dir.path(), NOW, move |seen, _| {
        if seen == Err(WaitNews::Waiting) {
            grows.insert(BUCKET, NAME, b"sechs!");
        }
    })
    .await;
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(left(dir.path()), [(NAME.to_owned(), b"sechs!".to_vec())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_taken_during_the_wait_asks_before_anything_is_replaced() {
    let other = || b"anders".to_vec();
    let second = "film (2).mp4".to_owned();
    for (choice, expected) in [
        (ConflictChoice::Skip, vec![(NAME.to_owned(), other())]),
        (ConflictChoice::Replace, vec![(NAME.to_owned(), body())]),
        (
            ConflictChoice::KeepBoth,
            vec![(second, body()), (NAME.to_owned(), other())],
        ),
    ] {
        let (fake, _) = source(&body(), Some("v1"), &[Break(10)]);
        let dir = tempfile::tempdir().expect("dir");
        let taken = dir.path().join(NAME);
        let path = format!("/{NAME}");
        let watch = move |seen, _: &CancellationToken| {
            if seen == Err(WaitNews::Waiting) {
                std::fs::write(&taken, "anders").expect("write");
            }
        };
        let from = device(&fake);
        let outcome = copy_answering(from, &path, dir.path(), NOW, Some(choice), watch).await;
        assert_eq!(outcome, Outcome::Done);
        let mut left = left(dir.path());
        left.sort();
        assert!(left == expected, "{choice:?}: a wrong file is left");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_opens_but_never_gives_a_byte_fails() {
    let (fake, _) = source(&body(), Some("v1"), &[Break(0); 100]);
    let (outcome, _, left) = run(&fake).await;
    assert_eq!(code(outcome), FilesErrorCode::Unreachable);
    assert!(left.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_without_its_source_is_waited_for_only_so_often() {
    let gone = Fail(StorageError::Protocol);
    let (fake, _) = source(&body(), Some("v1"), &[Break(10), gone, gone]);
    let (outcome, _, copied) = run(&fake).await;
    assert_eq!(outcome, Outcome::Done, "a short break passes");
    assert!(copied == [(NAME.to_owned(), body())]);

    let mut steps = vec![Break(10)];
    steps.extend([gone; 100]);
    let (fake, asked) = source(&body(), Some("v1"), &steps);
    let (outcome, _, left) = run(&fake).await;
    assert_eq!(code(outcome), FilesErrorCode::Unreachable);
    assert!(left.is_empty(), "a part file stays");
    let asked = asked.lock().expect("lock").len();
    assert!(asked < 30, "asked {asked} times");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_ends_the_wait_at_once() {
    let (fake, _) = source(&body(), Some("v1"), &[Break(10)]);
    let dir = tempfile::tempdir().expect("dir");
    const LONG: &[Duration] = &[Duration::from_secs(600)];
    let path = format!("/{NAME}");
    let copied = copy(device(&fake), &path, dir.path(), LONG, |seen, cancel| {
        if seen == Err(WaitNews::Waiting) {
            cancel.cancel();
        }
    });
    let outcome = tokio::time::timeout(Duration::from_secs(10), copied).await;
    assert_eq!(outcome, Ok(Outcome::Cancelled));
    assert!(left(dir.path()).is_empty());
}
