//! Running a plan (research R2, R4): each step against the places, the state of a file written only
//! after its step succeeded (FR-015), a failing file noted and the rest going on (FR-023), and the
//! cancel token checked between steps and handed to every copy (FR-026).

use std::collections::{BTreeMap, BTreeSet};

use tokio_util::sync::CancellationToken;

use super::model::{SyncRule, SyncRuleSide};
use super::place::{Facts, Listing, Place, Trashed};
use super::plan::{Deviation, Step};
use super::progress::Reporter;
use super::run_log::{RunItem, SyncRuleRunAction};
use super::store::{self, PendingRow, Seen, StateRow};
use crate::files::local::edit::check_new_path;
use crate::files::{FilesError, FilesErrorCode};
use crate::vault_gate::VaultDb;

mod copy;
mod ignore_files;
mod plan_facts;

use copy::{copy, still_listed, write};
use ignore_files::merge_ignore;
use plan_facts::{copy_totals, implied_folders, path_of, seen, side_of};

/// The largest file of this device whose hash a copy notes for later moves (research R5).
const HASH_AFTER_COPY: u64 = 64 * 1024 * 1024;

/// What the steps of a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    pub copied: u64,
    pub moved: u64,
    pub deleted: u64,
    pub conflicts: u64,
    pub adopted: u64,
    pub kept: u64,
    pub pending: u64,
    pub deviations: u64,
    pub errors: u64,
}

/// A mirrored deletion and where it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedFile {
    pub side: SyncRuleSide,
    pub path: String,
    pub to: Trashed,
}

/// The most failed files a run keeps by name; [`Counts::errors`] counts all of them.
pub const MAX_FAILURES: usize = 200;

/// Failed files in a row after which a run stops: a storage that refuses every file would be asked
/// thousands of times, for every run again, and answers with a limit or a ban.
pub const FAILURES_IN_A_ROW: u32 = 10;

/// Why a run stopped before its plan was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub code: FilesErrorCode,
    pub reason: String,
}

/// Whether `code` will fail every other file the same way: the place does not answer, refuses the
/// credentials or its host key, or is full.
pub(super) fn stops_the_run(code: FilesErrorCode) -> bool {
    matches!(
        code,
        FilesErrorCode::Unreachable
            | FilesErrorCode::Credentials
            | FilesErrorCode::HostKey
            | FilesErrorCode::NoSpace
    )
}

/// What [`execute`] reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Executed {
    pub counts: Counts,
    /// Files whose step failed, with the reason; the next run tries them again. Only the first
    /// [`MAX_FAILURES`] are named.
    pub failures: Vec<(String, String)>,
    /// Set when the run gave up before the end of its plan.
    pub stopped: Option<Stopped>,
    pub trashed: Vec<TrashedFile>,
    /// The conflict copies the run made (FR-012).
    pub conflict_copies: Vec<String>,
    /// Every file action, for the log (FR-043).
    pub items: Vec<RunItem>,
    /// The bytes of the files the run copied.
    pub bytes: u64,
    pub cancelled: bool,
}

/// Where a run writes and what it runs against.
pub struct Target<'a> {
    pub db: &'a VaultDb,
    pub device: &'a str,
    pub rule: &'a SyncRule,
    pub run_id: &'a str,
    pub source: &'a dyn Place,
    pub target: &'a dyn Place,
    pub source_listing: &'a Listing,
    pub target_listing: &'a Listing,
    pub state: &'a [StateRow],
    pub cancel: &'a CancellationToken,
    pub progress: &'a Reporter,
}

impl Target<'_> {
    fn place(&self, side: SyncRuleSide) -> &dyn Place {
        match side {
            SyncRuleSide::Source => self.source,
            SyncRuleSide::Target => self.target,
        }
    }

    fn listing(&self, side: SyncRuleSide) -> &Listing {
        match side {
            SyncRuleSide::Source => self.source_listing,
            SyncRuleSide::Target => self.target_listing,
        }
    }
}

/// Why a step stopped.
enum StepError {
    Cancelled,
    Failed(FilesError),
}

impl From<FilesError> for StepError {
    fn from(error: FilesError) -> Self {
        Self::Failed(error)
    }
}

/// Runs `steps` in their order.
pub async fn execute(target: &Target<'_>, steps: &[Step]) -> Executed {
    let state: BTreeMap<&str, &StateRow> = target
        .state
        .iter()
        .map(|row| (row.path.as_str(), row))
        .collect();
    let mut done = Executed::default();
    let (files, bytes) = copy_totals(target, steps);
    target.progress.planned(files, bytes);
    let mut in_a_row = 0u32;
    let implied = implied_folders(target, steps);
    // Paths whose version at the target could not be set aside: the copy that follows would
    // replace the version that has to stay (FR-012), so it waits for the next run.
    let mut aside_failed: BTreeSet<&str> = BTreeSet::new();
    for step in steps {
        if target.cancel.is_cancelled() {
            done.cancelled = true;
            break;
        }
        if let Step::Copy { path, .. } = step {
            if aside_failed.contains(path.as_str()) {
                continue;
            }
        }
        if let Step::Folder { side, path } = step {
            if implied.contains(&(*side, path.clone())) {
                continue;
            }
        }
        match run_step(target, &state, step, &mut done).await {
            Ok(()) => in_a_row = 0,
            Err(StepError::Cancelled) => {
                done.cancelled = true;
                break;
            }
            Err(StepError::Failed(error)) => {
                if let Step::Aside { path, .. } = step {
                    aside_failed.insert(path.as_str());
                }
                done.counts.errors += 1;
                done.items.push(
                    RunItem::new(SyncRuleRunAction::Error, side_of(step), path_of(step))
                        .detail(error.message.clone()),
                );
                // A name no system takes says nothing about the next file.
                if error.code != FilesErrorCode::InvalidName {
                    in_a_row += 1;
                }
                let stop = stops_the_run(error.code) || in_a_row >= FAILURES_IN_A_ROW;
                if done.failures.len() < MAX_FAILURES {
                    done.failures
                        .push((path_of(step).to_owned(), error.message.clone()));
                }
                if stop {
                    log::warn!(
                        "file_sync: a run stops after {} failed files: {}",
                        done.counts.errors,
                        error.message
                    );
                    done.stopped = Some(Stopped {
                        code: error.code,
                        reason: error.message,
                    });
                    break;
                }
            }
        }
    }
    done
}

async fn run_step(
    target: &Target<'_>,
    state: &BTreeMap<&str, &StateRow>,
    step: &Step,
    done: &mut Executed,
) -> Result<(), StepError> {
    match step {
        Step::Folder { side, path } => {
            target.place(*side).create_folder(path).await?;
        }
        Step::Move { side, from, to } => {
            let place = target.place(*side);
            place.rename(from, to).await?;
            let moved = place.stat(to).await?.ok_or_else(changed_meanwhile)?;
            let source = target.listing(side.other()).files.get(to.as_str());
            let mut row = StateRow {
                path: to.clone(),
                source: None,
                target: None,
                kept: false,
                hash: state.get(from.as_str()).and_then(|row| row.hash.clone()),
            };
            set_side(&mut row, *side, Some(seen(&moved)));
            set_side(&mut row, side.other(), source.map(seen));
            write(target, move |tx, device, rule| {
                store::remove_state(tx, device, rule, &row.path)?;
                store::put_state(tx, device, rule, &row)
            })
            .await?;
            let gone = from.clone();
            write(target, move |tx, device, rule| {
                store::remove_state(tx, device, rule, &gone)
            })
            .await?;
            done.items.push(
                RunItem::new(SyncRuleRunAction::Move, *side, from.clone()).detail(to.clone()),
            );
            done.counts.moved += 1;
        }
        Step::Aside { side, path, to } => {
            // The copy that follows would be refused; nothing moves for it.
            check_new_path(path, |_| true)?;
            target.place(*side).rename(path, to).await?;
            done.items.push(
                RunItem::new(SyncRuleRunAction::ConflictCopy, *side, path.clone())
                    .detail(to.clone()),
            );
            done.conflict_copies.push(to.clone());
            done.counts.conflicts += 1;
        }
        Step::Copy {
            from,
            path,
            replaces,
        } => {
            let planned = planned(target, *from, path)?;
            copy(target, *from, path, &planned, *replaces).await?;
            done.bytes += planned.size;
            done.items.push(RunItem::new(
                SyncRuleRunAction::Copy,
                from.other(),
                path.clone(),
            ));
            done.counts.copied += 1;
        }
        Step::Conflict { path, keep, aside } => {
            // Both sides get this name; refused before the other version moves away.
            check_new_path(path, |_| true)?;
            let planned = planned(target, *keep, path)?;
            let older = keep.other();
            let set_aside = put_aside(target, older, path, aside, done).await?;
            copy(target, *keep, path, &planned, false).await?;
            done.bytes += planned.size;
            done.items
                .push(RunItem::new(SyncRuleRunAction::Copy, older, path.clone()));
            done.counts.copied += 1;
            copy(target, older, aside, &set_aside, false).await?;
            done.bytes += set_aside.size;
            done.items
                .push(RunItem::new(SyncRuleRunAction::Copy, *keep, aside.clone()));
            done.counts.copied += 1;
        }
        Step::MergeIgnore {
            aside_source,
            aside_target,
        } => {
            merge_ignore(target, aside_source, aside_target, done).await?;
        }
        Step::Adopt { path, hash } => {
            let (source, target_seen) = (
                target.source_listing.files.get(path.as_str()),
                target.target_listing.files.get(path.as_str()),
            );
            let row = StateRow {
                path: path.clone(),
                source: source.map(seen),
                target: target_seen.map(seen),
                kept: false,
                hash: Some(hash.clone()),
            };
            write(target, move |tx, device, rule| {
                store::put_state(tx, device, rule, &row)
            })
            .await?;
            done.items.push(RunItem::new(
                SyncRuleRunAction::Adopt,
                SyncRuleSide::Source,
                path.clone(),
            ));
            done.counts.adopted += 1;
        }
        Step::Delete { side, path } => {
            // Changed here or back on the other side since the listing: it stays (FR-013).
            still_listed(target, *side, path).await?;
            // A file listed there under another case would answer for this name on a file system
            // that ignores case.
            let name = path.to_lowercase();
            let other = &target.listing(side.other()).files;
            if !other.keys().any(|listed| listed.to_lowercase() == name)
                && target.place(side.other()).stat(path).await?.is_some()
            {
                return Err(changed_meanwhile().into());
            }
            let to = target.place(*side).trash(path, target.run_id).await?;
            let gone = path.clone();
            write(target, move |tx, device, rule| {
                store::remove_state(tx, device, rule, &gone)
            })
            .await?;
            let mut item = RunItem::new(SyncRuleRunAction::Delete, *side, path.clone());
            item.trash = Some(to.clone());
            done.items.push(item);
            done.trashed.push(TrashedFile {
                side: *side,
                path: path.clone(),
                to,
            });
            done.counts.deleted += 1;
        }
        Step::Pending { side, path } => {
            let row = PendingRow {
                path: path.clone(),
                side: *side,
                found_run_id: target.run_id.to_owned(),
            };
            write(target, move |tx, device, rule| {
                store::put_pending(tx, device, rule, &row)
            })
            .await?;
            done.counts.pending += 1;
        }
        Step::Keep { path } => {
            if let Some(row) = state.get(path.as_str()) {
                let mut row = (*row).clone();
                row.kept = true;
                write(target, move |tx, device, rule| {
                    store::put_state(tx, device, rule, &row)
                })
                .await?;
            }
            done.counts.kept += 1;
        }
        Step::Report { path, what } => {
            // A file only at the target is noted, so it is reported once (FR-010).
            if *what == Deviation::Added {
                let row = StateRow {
                    path: path.clone(),
                    source: None,
                    target: target.target_listing.files.get(path.as_str()).map(seen),
                    kept: false,
                    hash: None,
                };
                write(target, move |tx, device, rule| {
                    store::put_state(tx, device, rule, &row)
                })
                .await?;
            }
            done.counts.deviations += 1;
        }
        Step::Forget { path } => {
            let gone = path.clone();
            write(target, move |tx, device, rule| {
                store::remove_state(tx, device, rule, &gone)
            })
            .await?;
        }
    }
    Ok(())
}

fn set_side(row: &mut StateRow, side: SyncRuleSide, value: Option<Seen>) {
    match side {
        SyncRuleSide::Source => row.source = value,
        SyncRuleSide::Target => row.target = value,
    }
}

fn changed_meanwhile() -> FilesError {
    FilesError::new(
        FilesErrorCode::Conflict,
        "the file changed while the run worked on it",
    )
}

/// The facts the plan saw of `path` on `side`.
fn planned(target: &Target<'_>, side: SyncRuleSide, path: &str) -> Result<Facts, FilesError> {
    target
        .listing(side)
        .files
        .get(path)
        .cloned()
        .ok_or_else(changed_meanwhile)
}

/// Moves the version of `path` on `side` to `aside` and returns its facts there.
async fn put_aside(
    target: &Target<'_>,
    side: SyncRuleSide,
    path: &str,
    aside: &str,
    done: &mut Executed,
) -> Result<Facts, FilesError> {
    let place = target.place(side);
    place.rename(path, aside).await?;
    done.conflict_copies.push(aside.to_owned());
    done.items
        .push(RunItem::new(SyncRuleRunAction::ConflictCopy, side, path).detail(aside.to_owned()));
    done.counts.conflicts += 1;
    place.stat(aside).await?.ok_or_else(changed_meanwhile)
}

#[cfg(test)]
#[path = "execute_tests.rs"]
mod tests;
