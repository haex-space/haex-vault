//! A copy the vault closed on, and the next session that goes on with it (spec 125 US4, research R8).
//! The end of the app at a given point is a row and a part file as that point leaves them.

use std::sync::{Arc, Mutex};

use super::super::super::interrupted;
use super::super::resume::tests::{body, code, device, left, source, Break, BUCKET, NAME, NOW};
use super::*;
use crate::files::transfer::local::{Hooks, Outcome, Removal, Waiting};
use crate::files::transfer::remote::run_kept;
use crate::files::transfer::remote_plan::prepare_remote;
use crate::files::FilesErrorCode;
use crate::remote_storage::test_support::{vault, FakeStore};

/// How a session ends early, once so many bytes were read.
#[derive(Clone, Copy)]
enum End {
    Closed(u64),
    Cancelled(u64),
    /// Cancelled by the user, and the vault closes before the copy has ended.
    CancelledThenClosed(u64),
}

struct Session {
    outcome: Outcome,
    news: Vec<WaitNews>,
    asked: Vec<String>,
    /// How many bytes the row was behind, looked at after more than [`PART`] were read.
    behind: Vec<u64>,
}

struct Fixture {
    _vault: tempfile::TempDir,
    db: VaultDb,
    device: Uuid,
    target: tempfile::TempDir,
    fake: Arc<FakeStore>,
    path: &'static str,
}

impl Fixture {
    fn new(fake: Arc<FakeStore>, path: &'static str) -> Self {
        let (vault, db) = vault();
        Self {
            _vault: vault,
            db,
            device: Uuid::new_v4(),
            target: tempfile::tempdir().expect("target"),
            fake,
            path,
        }
    }

    /// The copy of the vault, as the next session finds it.
    fn row(&self) -> Option<Interrupted> {
        let rows = self
            .db
            .read_blocking(|q| interrupted::list(q, self.device, i64::MAX))
            .expect("list");
        assert!(rows.len() < 2, "one copy, one row");
        rows.into_iter().next()
    }

    fn state(&self) -> Current {
        self.row().expect("a row").state.current.expect("a file")
    }

    /// Changes the row as the end of the app at another point would leave it.
    fn change(&self, change: impl FnOnce(&mut Current)) {
        let mut state = self.row().expect("a row").state;
        change(state.current.as_mut().expect("a file"));
        self.db
            .write_blocking(|tx| interrupted::save(tx, "copy", &state, 1))
            .expect("save");
    }

    fn files(&self) -> Vec<(String, Vec<u8>)> {
        left(self.target.path())
    }

    /// One session: starts the copy, or goes on with the row that is there.
    async fn session(&self, end: Option<End>, answer: Option<ConflictChoice>) -> Session {
        let job = RemoteJob {
            op: TransferOp::Copy,
            from: device(&self.fake),
            sources: vec![self.path.to_owned()],
            to: Side::Device,
            target: self.target.path().to_string_lossy().into_owned(),
            known_free: false,
        };
        let (closing, given_up) = (CancellationToken::new(), CancellationToken::new());
        let keep = Keep {
            db: self.db.clone(),
            device: self.device,
            id: "copy".to_owned(),
            closing: closing.clone(),
            given_up: given_up.clone(),
        };
        let (row, db, device) = (self.row(), self.db.clone(), self.device);
        tokio::task::spawn_blocking(move || {
            let handle = tokio::runtime::Handle::current();
            let plan = match row {
                Some(copy) => Plan::of_items(copy.items),
                None => prepare_remote(&job, &handle, |_| None).expect("prepare"),
            };
            let cancel = closing.child_token();
            let (news, asked) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
            let mut behind = Vec::new();
            let hooks = Hooks {
                cancel: &cancel,
                ask: &mut |name| {
                    asked.lock().unwrap().push(name.to_owned());
                    answer.map(|choice| (choice, false))
                },
                progress: &mut |progress| {
                    let done = progress.bytes_done;
                    match end {
                        Some(End::Closed(at)) if done >= at => closing.cancel(),
                        Some(End::Cancelled(at)) if done >= at => {
                            given_up.cancel();
                            cancel.cancel();
                        }
                        Some(End::CancelledThenClosed(at)) if done >= at => {
                            given_up.cancel();
                            closing.cancel();
                        }
                        _ => {}
                    }
                    if done > PART as u64 && progress.items_done == 0 {
                        let row = db.read_blocking(|q| interrupted::load(q, device, "copy"));
                        behind.push(done - row.expect("read").expect("the row").bytes_done());
                    }
                },
                removal: Removal::Permanent,
                rename: &|from, to| std::fs::rename(from, to),
                waiting: Some(Waiting {
                    tell: &mut |told| news.lock().unwrap().push(told),
                    waits: NOW,
                }),
            };
            let outcome = run_kept(&job, &plan, &handle, &[], hooks, Some(keep));
            Session {
                outcome,
                news: news.into_inner().unwrap(),
                asked: asked.into_inner().unwrap(),
                behind,
            }
        })
        .await
        .expect("join")
    }

    async fn closed_at(&self, bytes: u64) {
        let session = self.session(Some(End::Closed(bytes)), None).await;
        assert_eq!(session.outcome, Outcome::Cancelled);
    }

    async fn go_on(&self) -> Session {
        self.session(None, None).await
    }

    fn is_complete(&self) {
        assert!(
            self.files() == [(NAME.to_owned(), body())],
            "the right bytes and no part file, but {:?}",
            self.files()
                .iter()
                .map(|(name, bytes)| (name, bytes.len()))
                .collect::<Vec<_>>()
        );
        assert!(self.row().is_none(), "the row goes with the copy");
    }
}

fn film(mark: Option<&str>) -> (Fixture, super::super::resume::tests::Asked) {
    let (fake, asked) = source(&body(), mark, &[]);
    (Fixture::new(fake, "/film.mp4"), asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn after_closing_it_goes_on_at_the_byte_it_stopped_at() {
    let (copy, asked) = film(Some("v1"));
    copy.closed_at(300_000).await;
    let (at, files) = (copy.state(), copy.files());
    assert!(at.checkpoint >= 300_000 && at.checkpoint < 1_000_000);
    assert_eq!(files.len(), 1, "only the part file");
    assert_ne!(files[0].0, NAME, "never under the final name (FR-014)");

    let session = copy.go_on().await;
    assert_eq!((session.outcome, session.news), (Outcome::Done, vec![]));
    assert_eq!(
        asked.lock().unwrap()[1..],
        [(at.checkpoint, Some("v1".to_owned()))],
        "no byte is read twice, and of the same version"
    );
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn it_can_be_closed_several_times() {
    let (copy, _) = film(Some("v1"));
    for at in [200_000, 500_000, 800_000] {
        copy.closed_at(at).await;
    }
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_after_the_checkpoint_are_not_trusted() {
    let (copy, _) = film(Some("v1"));
    copy.closed_at(600_000).await;
    let part = copy.state().part;
    let mut bytes = std::fs::read(&part).unwrap();
    bytes[400_000..].fill(0);
    bytes.extend([7; 1000]);
    std::fs::write(&part, bytes).unwrap();
    copy.change(|file| {
        file.checkpoint = 400_000;
        file.part_sha256 = Some(hex(&Sha256::digest(&body()[..400_000])));
    });
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_somebody_changed_is_not_used() {
    let (copy, asked) = film(Some("v1"));
    copy.closed_at(600_000).await;
    let part = copy.state().part;
    let mut bytes = std::fs::read(&part).unwrap();
    bytes[100] ^= 1;
    std::fs::write(&part, bytes).unwrap();
    let session = copy.go_on().await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(session.news, [WaitNews::Restarted]);
    assert_eq!(asked.lock().unwrap()[1], (0, None));
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkpoint_is_noted_while_it_runs() {
    let big: Vec<u8> = (0..20 * 1024 * 1024u32).map(|i| (i % 249) as u8).collect();
    let (fake, _) = source(&big, Some("v1"), &[Break(17 * 1024 * 1024)]);
    let copy = Fixture::new(fake, "/film.mp4");
    let session = copy.go_on().await;
    assert_eq!(session.outcome, Outcome::Done);
    assert!(!session.behind.is_empty());
    assert!(
        session.behind.iter().all(|behind| *behind < PART as u64),
        "a break costs at most 8 MiB (FR-015)"
    );
    assert!(copy.files() == [(NAME.to_owned(), big)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_its_part_file_it_starts_again_and_says_so() {
    for shorter in [None, Some(10)] {
        let (copy, asked) = film(Some("v1"));
        copy.closed_at(300_000).await;
        let part = copy.state().part;
        match shorter {
            Some(len) => File::options()
                .write(true)
                .open(&part)
                .and_then(|file| file.set_len(len))
                .unwrap(),
            None => std::fs::remove_file(&part).unwrap(),
        }
        let session = copy.go_on().await;
        assert_eq!(session.outcome, Outcome::Done);
        assert_eq!(session.news, [WaitNews::Restarted]);
        assert_eq!(asked.lock().unwrap()[1], (0, None));
        copy.is_complete();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_without_a_strong_mark_starts_again() {
    let (copy, _) = film(None);
    copy.closed_at(300_000).await;
    assert_eq!(copy.state().checkpoint, 0);
    let session = copy.go_on().await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(session.news, [WaitNews::Restarted], "FR-013");
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_copy_leaves_nothing() {
    for end in [End::Cancelled(300_000), End::CancelledThenClosed(300_000)] {
        let (copy, _) = film(Some("v1"));
        let session = copy.session(Some(end), None).await;
        assert_eq!(session.outcome, Outcome::Cancelled);
        assert!(copy.files().is_empty() && copy.row().is_none());
    }
}

/// The target can be a folder others write to: what they put in the place of the part file must not
/// lead the copy into another file, whether by a link or by a second name of it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_that_leads_elsewhere_is_not_written_through() {
    // Also when the other file begins with the very bytes of the copy.
    for (symbolic, same) in [(true, false), (false, false), (true, true), (false, true)] {
        let (copy, _) = film(Some("v1"));
        copy.closed_at(300_000).await;
        let (part, elsewhere) = (copy.state().part, tempfile::tempdir().unwrap());
        let private = elsewhere.path().join("private");
        let secret = if same { body() } else { vec![7u8; 1_000_000] };
        std::fs::write(&private, &secret).unwrap();
        std::fs::remove_file(&part).unwrap();
        if symbolic {
            std::os::unix::fs::symlink(&private, &part).unwrap();
        } else {
            std::fs::hard_link(&private, &part).unwrap();
        }
        let session = copy.go_on().await;
        assert_eq!(session.outcome, Outcome::Done);
        assert_eq!(session.news, [WaitNews::Restarted]);
        assert!(
            std::fs::read(&private).unwrap() == secret,
            "{symbolic} {same}"
        );
        copy.is_complete();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_changed_meanwhile_fails_and_leaves_nothing() {
    let (copy, _) = film(Some("v1"));
    copy.closed_at(300_000).await;
    let refuse = |_: &str, _: u64, expected: Option<&str>| {
        assert_eq!(expected, Some("v1"));
        Err(crate::remote_storage::StorageError::Conflict)
    };
    *copy.fake.versions.lock().unwrap() = Some(Box::new(refuse));
    let session = copy.go_on().await;
    assert_eq!(code(session.outcome), FilesErrorCode::Conflict);
    assert!(copy.files().is_empty() && copy.row().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_goes_on_in_its_middle() {
    let (fake, asked) = source(&body(), Some("v1"), &[]);
    for name in ["a", "b", "c"] {
        fake.insert(BUCKET, &format!("ordner/{name}"), &body());
    }
    let copy = Fixture::new(fake, "/ordner");
    copy.closed_at(1_400_000).await;
    assert_eq!(copy.row().unwrap().state.items_done, 1);

    let session = copy.go_on().await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(session.asked, [""; 0], "finished files do not ask");
    assert_eq!(asked.lock().unwrap().len(), 4, "a, b in two reads, c");
    let mut files = left(&copy.target.path().join("ordner"));
    files.sort();
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert!(files.iter().all(|(_, bytes)| *bytes == body()));
    assert!(copy.row().is_none());
}

/// A copy whose part file is complete and whose last step was noted.
async fn before_the_name() -> (Fixture, Paths) {
    let (copy, _) = film(Some("v1"));
    copy.closed_at(300_000).await;
    let (part, place) = (copy.state().part, copy.target.path().join(NAME));
    std::fs::write(&part, body()).unwrap();
    let sha256 = hex(&Sha256::digest(body()));
    copy.change(|file| {
        file.last_step = Some(LastStep {
            path: file.place.clone(),
            size: 1_000_000,
            sha256,
        });
    });
    let refuse = |_: &str, _: u64, _: Option<&str>| panic!("nothing is left to read");
    *copy.fake.versions.lock().unwrap() = Some(Box::new(refuse));
    (copy, Paths { part, place })
}

struct Paths {
    part: PathBuf,
    place: PathBuf,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_complete_part_file_only_gets_its_name() {
    let (copy, _) = before_the_name().await;
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_got_its_name_is_done() {
    // Renamed, and with hard links also between the new name and the end of the old one.
    for linked in [false, true] {
        let (copy, paths) = before_the_name().await;
        if linked {
            std::fs::hard_link(&paths.part, &paths.place).unwrap();
        } else {
            std::fs::rename(&paths.part, &paths.place).unwrap();
        }
        let session = copy.go_on().await;
        assert_eq!(session.outcome, Outcome::Done);
        assert_eq!(session.asked, [""; 0], "it is the copy's own file");
        copy.is_complete();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn another_file_of_that_name_is_never_taken_for_it() {
    let mut other = body();
    other[0] ^= 1;
    let (copy, paths) = before_the_name().await;
    std::fs::write(&paths.place, &other).unwrap();
    let session = copy.session(None, Some(ConflictChoice::KeepBoth)).await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(session.asked, [NAME]);
    let mut files = copy.files();
    files.sort();
    assert!(
        files
            == [
                ("film (2).mp4".to_owned(), body()),
                (NAME.to_owned(), other)
            ]
    );
    assert!(copy.row().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_at_the_question_nothing_of_it_stays() {
    let (copy, paths) = before_the_name().await;
    std::fs::write(&paths.place, "anderes").unwrap();
    let session = copy.session(None, None).await;
    assert_eq!(session.outcome, Outcome::Cancelled);
    assert_eq!(session.asked, [NAME]);
    assert_eq!(copy.files(), [(NAME.to_owned(), b"anderes".to_vec())]);
    assert!(copy.row().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_the_row_does_not_name_does_not_stay() {
    let (copy, _) = film(Some("v1"));
    // A trigger is schema, which the CRDT write path does not create.
    #[allow(clippy::disallowed_methods)]
    let schema = |sql: &str| {
        let run = |conn: &mut haex_crdt::rusqlite::Connection| Ok(conn.execute_batch(sql)?);
        copy.db.with_connection(run).expect("schema");
    };
    schema(
        "CREATE TRIGGER refused BEFORE UPDATE ON haex_files_interrupted_no_sync \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    copy.closed_at(300_000).await;
    assert!(copy.files().is_empty(), "nothing could find it again");
    schema("DROP TRIGGER refused");
    assert_eq!(copy.go_on().await.outcome, Outcome::Done);
    copy.is_complete();
}

/// A folder in the place of the part file is what cannot be deleted on every system.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_file_that_cannot_go_keeps_the_row() {
    for placed in [true, false] {
        let (copy, paths) = before_the_name().await;
        std::fs::remove_file(&paths.part).unwrap();
        std::fs::create_dir(&paths.part).unwrap();
        let there = if placed { body() } else { b"anderes".to_vec() };
        std::fs::write(&paths.place, there).unwrap();
        let skip = Some(ConflictChoice::Skip);
        let session = copy.session(None, skip).await;
        assert!(matches!(session.outcome, Outcome::Failed(_)), "{placed}");
        assert_eq!(copy.state().part, paths.part, "it can still be found");

        std::fs::remove_dir(&paths.part).unwrap();
        assert_eq!(copy.session(None, skip).await.outcome, Outcome::Done);
        assert!(copy.row().is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn left_out_for_its_name_nothing_of_it_stays() {
    let (copy, paths) = before_the_name().await;
    std::fs::write(&paths.place, "anderes").unwrap();
    let session = copy.session(None, Some(ConflictChoice::Skip)).await;
    assert_eq!(session.outcome, Outcome::Done);
    assert_eq!(copy.files(), [(NAME.to_owned(), b"anderes".to_vec())]);
    assert!(copy.row().is_none());
}
