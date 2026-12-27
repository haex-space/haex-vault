//! Runs of a one-way rule between two real folders (spec 061 Story 1, SC-002, SC-004, SC-005):
//! first and second run, the target's measured time in the state, an abort mid-run, a failing
//! file, links, the delete modes, changes at the target, a known place that lists empty, a missing
//! or unreadable root, first meetings and the rule trash; and runs of a two-way rule (Story 2): both directions, conflict
//! copies on both sides, deleted against changed, moves, merged exclusion files, and a waiting
//! deletion that goes when its file comes back.

// These tests insert devices directly, which the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use haex_crdt::rusqlite::params;

use super::*;
use crate::file_sync::execute::FAILURES_IN_A_ROW;
use crate::file_sync::model::{
    SyncRuleDeleteMode, SyncRuleDirection, SyncRuleDraft, SyncRulePlace,
};
use crate::file_sync::place::{Facts, Listing, Trashed};
use crate::file_sync::place_device::DevicePlace;
use crate::file_sync::place_storage::StoragePlace;
use crate::file_sync::progress::SyncRulePhase;
use crate::file_sync::test_support::MemPlace;
use crate::files::storage_source::StorageFiles;
use crate::files::transfer::remote::Side;
use crate::files::{FilesError, FilesErrorCode, SourceRef};
use crate::remote_storage::test_support::{access, vault, FakeStore, Op};

#[path = "run_file_rules_tests.rs"]
mod file_rules;
#[path = "run_guarded_places_tests.rs"]
mod guarded_places;
#[path = "run_one_way_runs_tests.rs"]
mod one_way_runs;
#[path = "run_two_way_runs_tests.rs"]
mod two_way_runs;

const DEVICE: &str = "11111111-1111-4111-8111-111111111111";

struct World {
    _dir: tempfile::TempDir,
    _vault: tempfile::TempDir,
    db: VaultDb,
    source: PathBuf,
    target: PathBuf,
    rule: SyncRule,
}

fn world(mode: SyncRuleDeleteMode) -> World {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let (source, target) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    let (vault_dir, db) = vault();
    let draft = SyncRuleDraft {
        name: "Test".to_owned(),
        source: SyncRulePlace {
            location: SourceRef::Device,
            path: source.to_string_lossy().into_owned(),
        },
        target: SyncRulePlace {
            location: SourceRef::Device,
            path: target.to_string_lossy().into_owned(),
        },
        source_kind: None,
        direction: SyncRuleDirection::SourceToTarget,
        delete_mode: mode,
        interval_secs: 900,
        enabled: true,
        allow_decrypted: false,
    };
    let stored = draft.clone();
    db.write_blocking(move |tx| {
        tx.execute(
            "INSERT INTO known_devices (installation_uuid, vault_device_uuid, alias, first_seen) \
             VALUES ('inst', ?1, 'Laptop', 0)",
            params![DEVICE],
        )?;
        store::insert_rule(tx, DEVICE, "r1", &stored, "2026-10-27T00:00:00Z")?;
        Ok(())
    })
    .unwrap();
    let rule = db
        .read_blocking(|r| Ok(store::rule(r, DEVICE, "r1")))
        .unwrap()
        .unwrap()
        .unwrap();
    World {
        _dir: dir,
        _vault: vault_dir,
        db,
        source,
        target,
        rule,
    }
}

impl World {
    async fn run_with(
        &self,
        source: &dyn Place,
        target: &dyn Place,
        cancel: &CancellationToken,
    ) -> RunReport {
        self.run_reporting(source, target, cancel, &Reporter::silent())
            .await
    }

    async fn run_reporting(
        &self,
        source: &dyn Place,
        target: &dyn Place,
        cancel: &CancellationToken,
        progress: &Reporter,
    ) -> RunReport {
        let now = || "2026-10-27T12:00:00Z".to_owned();
        run(
            &RunContext {
                db: &self.db,
                device: DEVICE,
                device_name: "Laptop",
                today: "2026-10-27",
                now: &now,
                run_id: "run1",
                cause: run_log::SyncRuleRunCause::Manual,
                cancel,
                progress,
            },
            &self.rule,
            source,
            target,
            Started::now(),
        )
        .await
    }

    async fn run(&self) -> RunReport {
        self.run_with(
            &DevicePlace::with_rule_trash(&self.source),
            &DevicePlace::with_rule_trash(&self.target),
            &CancellationToken::new(),
        )
        .await
    }

    fn state(&self) -> Vec<StateRow> {
        self.db
            .read_blocking(|r| Ok(store::state(r, DEVICE, "r1")))
            .unwrap()
            .unwrap()
    }
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = walkdir::WalkDir::new(dir)
        .min_depth(1)
        .into_iter()
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            e.path()
                .strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// A device place that cancels the run after `after` stats of copied files.
struct Tripwire {
    inner: DevicePlace,
    cancel: CancellationToken,
    stats: AtomicUsize,
    after: usize,
    fail_ignore_write: bool,
    /// A file that is written to again each time the place is asked for a file.
    grows: Option<PathBuf>,
}

#[async_trait]
impl Place for Tripwire {
    async fn list_tree(&self, cancel: &CancellationToken) -> Result<Listing, FilesError> {
        self.inner.list_tree(cancel).await
    }
    async fn stat(&self, path: &str) -> Result<Option<Facts>, FilesError> {
        if self.stats.fetch_add(1, Ordering::SeqCst) + 1 == self.after {
            self.cancel.cancel();
        }
        if let Some(file) = &self.grows {
            let mut content = std::fs::read(file).unwrap();
            content.push(b'.');
            std::fs::write(file, content).unwrap();
        }
        self.inner.stat(path).await
    }
    async fn hash(&self, path: &str, cancel: &CancellationToken) -> Result<String, FilesError> {
        self.inner.hash(path, cancel).await
    }
    async fn create_folder(&self, path: &str) -> Result<(), FilesError> {
        self.inner.create_folder(path).await
    }
    async fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        self.inner.rename(from, to).await
    }
    async fn delete(&self, path: &str) -> Result<(), FilesError> {
        self.inner.delete(path).await
    }
    async fn trash(&self, path: &str, run: &str) -> Result<Trashed, FilesError> {
        self.inner.trash(path, run).await
    }
    async fn read_text(&self, path: &str, max: usize) -> Result<Option<String>, FilesError> {
        self.inner.read_text(path, max).await
    }
    async fn write_text(&self, path: &str, text: &str) -> Result<(), FilesError> {
        if self.fail_ignore_write && path == ".haex-ignore" {
            return Err(FilesError {
                code: crate::files::FilesErrorCode::NoAccess,
                message: "test write failure".to_owned(),
            });
        }
        self.inner.write_text(path, text).await
    }
    fn side(&self) -> Side {
        self.inner.side()
    }
    fn full_path(&self, path: &str) -> String {
        self.inner.full_path(path)
    }
}

/// A device place whose files cannot be checked after a copy: the place answers every file the same
/// way, as a storage does that limits or refuses an account.
struct Refusing {
    inner: DevicePlace,
    code: FilesErrorCode,
    asked: AtomicUsize,
}

#[async_trait]
impl Place for Refusing {
    async fn list_tree(&self, cancel: &CancellationToken) -> Result<Listing, FilesError> {
        self.inner.list_tree(cancel).await
    }
    async fn stat(&self, _path: &str) -> Result<Option<Facts>, FilesError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Err(FilesError::new(self.code, "the place refuses"))
    }
    async fn hash(&self, path: &str, cancel: &CancellationToken) -> Result<String, FilesError> {
        self.inner.hash(path, cancel).await
    }
    async fn create_folder(&self, path: &str) -> Result<(), FilesError> {
        self.inner.create_folder(path).await
    }
    async fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        self.inner.rename(from, to).await
    }
    async fn delete(&self, path: &str) -> Result<(), FilesError> {
        self.inner.delete(path).await
    }
    async fn trash(&self, path: &str, run: &str) -> Result<Trashed, FilesError> {
        self.inner.trash(path, run).await
    }
    async fn read_text(&self, path: &str, max: usize) -> Result<Option<String>, FilesError> {
        self.inner.read_text(path, max).await
    }
    async fn write_text(&self, path: &str, text: &str) -> Result<(), FilesError> {
        self.inner.write_text(path, text).await
    }
    fn side(&self) -> Side {
        self.inner.side()
    }
    fn full_path(&self, path: &str) -> String {
        self.inner.full_path(path)
    }
}

async fn run_against_refusing(code: FilesErrorCode, files: usize) -> (RunReport, usize) {
    let w = world(SyncRuleDeleteMode::Keep);
    for n in 0..files {
        write(&w.source.join(format!("f{n:03}.txt")), "x");
    }
    let target = Refusing {
        inner: DevicePlace::with_rule_trash(&w.target),
        code,
        asked: AtomicUsize::new(0),
    };
    let report = w
        .run_with(
            &DevicePlace::with_rule_trash(&w.source),
            &target,
            &CancellationToken::new(),
        )
        .await;
    (report, target.asked.load(Ordering::SeqCst))
}

fn both(mode: SyncRuleDeleteMode) -> World {
    let mut w = world(mode);
    w.rule.direction = SyncRuleDirection::Both;
    w
}

/// Writes `content` with a modification time `secs` after 1970.
fn write_at(path: &Path, content: &str, secs: i64) {
    write(path, content);
    filetime::set_file_mtime(path, filetime::FileTime::from_unix_time(secs, 0)).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[path = "perf_tests.rs"]
mod perf;

// ---- file rules (spec 074) ----

use crate::file_sync::model::SyncRuleSourceKind;
use crate::file_sync::place_file::OneFilePlace;

const FILE: &str = "Haushalt.ods";

/// A file rule: the source folder holds `Haushalt.ods` and another file, the target folder is empty.
fn file_world() -> World {
    let mut w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join(FILE), "eins");
    write(&w.source.join("anderes.txt"), "x");
    w.rule.source_kind = SyncRuleSourceKind::File;
    w.rule.source.path = w.source.join(FILE).to_string_lossy().into_owned();
    w
}

impl World {
    /// The two sides of a file rule as `open_rule_place` wraps them: the folder of the rule's source
    /// file and the target folder, each showing the file's name.
    fn file_places(&self) -> (OneFilePlace, OneFilePlace) {
        let path = Path::new(&self.rule.source.path);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        (
            OneFilePlace::new(
                Box::new(DevicePlace::with_rule_trash(path.parent().unwrap())),
                name.clone(),
            ),
            OneFilePlace::new(Box::new(DevicePlace::with_rule_trash(&self.target)), name),
        )
    }

    async fn run_file(&self) -> RunReport {
        let (source, target) = self.file_places();
        self.run_with(&source, &target, &CancellationToken::new())
            .await
    }
}

// ---- a source that is gone, a copy that is gone, both ways (spec 074) ----

use crate::file_sync::model::SyncRuleDirection as Direction;

/// The target folder's copy and the source folder's file are both still there.
fn both_still_there(w: &World, content: &str) {
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        content,
        "the copy is untouched"
    );
    assert_eq!(names(&w.target), [FILE], "nothing else appeared or went");
}

async fn invalid_run(w: &World, reason: &str) {
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::InvalidSource, "{report:?}");
    assert_eq!(report.error.as_deref(), Some(reason), "{report:?}");
    assert_eq!(report.counts.copied, 0);
    assert_eq!(report.counts.deleted, 0);
    assert!(report.items.is_empty());
    let rule =
        w.db.read_blocking(|r| Ok(store::rule(r, DEVICE, "r1")))
            .unwrap()
            .unwrap()
            .unwrap();
    assert_eq!(rule.last_outcome, Some(SyncRuleOutcome::InvalidSource));
    assert_eq!(rule.last_error.as_deref(), Some(reason));
}
