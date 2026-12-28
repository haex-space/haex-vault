//! Writing an import (spec 034, US7, research R12): in steps, so that no transaction grows with the
//! file. First the folders, then **each entry in a write of its own** (with its tags, custom
//! fields, passkeys and history states), then **each attachment in a write of its own**. Every row
//! created goes into an in-memory ledger; a fatal error or a cancel removes what the ledger holds
//! again, entries first and the binaries the import inserted last (phase `rollback`). A problem at
//! one place does not stop the run, it goes to the report.
//!
//! The in-memory ledger is the plain choice for a first version. A crash in the middle leaves the
//! rows written so far; duplicate detection (title, user name, address) makes a repeated run skip
//! them. ponytail: ceiling is a crash mid-import (the user deletes the leftovers or re-runs with
//! "skip duplicates"); upgrade path is a `_no_sync` table of import runs that a restart can finish
//! rolling back.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::apply_extras::{self, Extras};
use super::report::{folder_path, ReportBuilder};
use super::{duplicate_key, failed, ExistingKeys, ImportAttachment, ImportModel, Problem};
use crate::error::{HaexError, Result};
use crate::passwords::model::ImportReport;
use crate::passwords::ATTACHMENT_LIMIT_BYTES;
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

mod entries;
mod groups;
mod rollback;

use entries::{write_attachment, write_item};
use groups::{icon_text, write_groups};
use rollback::rollback;

/// What to do with an entry the vault already has (FR-023).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "lowercase")]
pub enum OnDuplicate {
    Skip,
    Create,
}

/// The phase a progress event reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Groups,
    Items,
    Attachments,
    Rollback,
}

/// The payload of `passwords-import-progress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    pub phase: Phase,
}

/// A step of a run, for the tests that inject a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Group,
    Item(usize),
    Extras,
    Attachment(usize),
}

/// How a run is controlled from outside: the cancel flag, and (for tests) a fault injector that may
/// fail a step before it is written.
pub struct Control<'a> {
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(Progress) + Send + Sync),
    pub inject: Option<&'a (dyn Fn(Step) -> Option<HaexError> + Send + Sync)>,
}

/// What the run created, in order. Rows go in only after their write committed.
#[derive(Default)]
struct Ledger {
    groups: Vec<String>,
    items: Vec<String>,
    binaries: Vec<String>,
    tag_colors: Vec<(String, Option<String>)>,
    passkeys: Vec<String>,
    presets: Vec<String>,
    trash_created: bool,
    /// The tags the vault had before the run; a tag that was not there and has no entry any more is
    /// the run's and goes with the rollback.
    initial_tags: HashSet<String>,
}

/// An attachment still to write once its entry exists.
struct Job {
    item_id: String,
    file_name: String,
    bytes: Vec<u8>,
    /// The history state this attachment belongs to, for one of a state; `None` for the current one.
    /// The link row waits for the binary (the table points at it), so it is written here.
    snapshot_id: Option<String>,
    /// The last write of an entry takes the snapshot of its current state.
    last_current: bool,
}

struct ItemOutcome {
    id: String,
    /// The passkeys written; one the vault already had is a problem instead.
    passkeys: u32,
    /// The ids of the history states written, in the order of the model.
    state_ids: Vec<String>,
    new_binaries: Vec<String>,
    problems: Vec<Problem>,
}

/// Writes the model. On a fatal error or a cancel the ledger is rolled back and the error returned
/// (`ImportFailed { reason: "cancelled" }` for a cancel).
pub async fn run(
    db: &VaultDb,
    mut model: ImportModel,
    existing: &ExistingKeys,
    on_duplicate: OnDuplicate,
    control: &Control<'_>,
) -> Result<ImportReport> {
    let initial_tags = db
        .read(|q| {
            q.query_map("SELECT id FROM haex_passwords_tags", params![], |r| {
                r.get::<_, String>(0)
            })
            .map(|ids| ids.into_iter().collect::<HashSet<_>>())
        })
        .await?;
    let mut ledger = Ledger {
        initial_tags,
        ..Ledger::default()
    };
    match write_all(db, &mut model, existing, on_duplicate, control, &mut ledger).await {
        Ok(report) => Ok(report),
        Err(error) => {
            rollback(db, &ledger, control).await;
            Err(error)
        }
    }
}

fn check(control: &Control<'_>, step: Step) -> Result<()> {
    if control.cancel.load(Ordering::SeqCst) {
        return Err(failed("cancelled"));
    }
    if let Some(inject) = control.inject {
        if let Some(error) = inject(step) {
            return Err(error);
        }
    }
    Ok(())
}

async fn write_all(
    db: &VaultDb,
    model: &mut ImportModel,
    existing: &ExistingKeys,
    on_duplicate: OnDuplicate,
    control: &Control<'_>,
    ledger: &mut Ledger,
) -> Result<ImportReport> {
    let skipped: Vec<bool> = model
        .items
        .iter()
        .map(|item| {
            on_duplicate == OnDuplicate::Skip
                && existing.contains(&duplicate_key(
                    item.title.as_deref(),
                    item.username.as_deref(),
                    item.url.as_deref(),
                ))
        })
        .collect();
    let attachment_total: usize = model
        .items
        .iter()
        .zip(&skipped)
        .filter(|(_, skip)| !**skip)
        .map(|(item, _)| {
            item.attachments.len()
                + item
                    .history
                    .iter()
                    .map(|s| s.attachments.len())
                    .sum::<usize>()
        })
        .sum();
    let total = (model.groups.len() + model.items.len() + attachment_total) as u32;
    let mut done = 0u32;
    let mut report = ReportBuilder::default();
    let progress = |done: u32, phase: Phase| (control.progress)(Progress { done, total, phase });

    // Folders, in one write: they are few and small.
    check(control, Step::Group)?;
    let needs_trash =
        model.groups.iter().any(|g| g.is_recycle_bin) || model.items.iter().any(|i| i.trashed);
    let groups = model.groups.clone();
    let group_result = db
        .write(move |tx| write_groups(tx, &groups, needs_trash).map_err(Into::into))
        .await?;
    report.folders = group_result.created.len() as u32;
    ledger.groups = group_result.created;
    ledger.binaries.extend(group_result.new_binaries);
    ledger.trash_created = group_result.trash_created;
    done += model.groups.len() as u32;
    progress(done, Phase::Groups);
    let group_ids = Arc::new(group_result.ids);

    // Spec 036, FR-050: the ids are given before writing, so KeePass references become haex-vault
    // placeholders in the first state of each entry.
    let (converted, left_as_text) = super::apply_references::prepare(&mut model.items, &skipped);
    report.references_converted = converted;
    report.references_left_as_text = left_as_text;
    // After the references: the field that keeps a full tag name holds it as it was.
    super::long_tags::bound_tags(model, &skipped);

    // Entries, each in a write of its own.
    let mut jobs: Vec<Job> = Vec::new();
    let items = std::mem::take(&mut model.items);
    for (index, mut item) in items.into_iter().enumerate() {
        if skipped[index] {
            report.skipped_duplicates += 1;
            done += 1;
            progress(done, Phase::Items);
            continue;
        }
        check(control, Step::Item(index))?;
        let attachments = std::mem::take(&mut item.attachments);
        let mut history_attachments: Vec<Vec<ImportAttachment>> = Vec::new();
        for state in &mut item.history {
            history_attachments.push(std::mem::take(&mut state.attachments));
        }
        let has_current = !attachments.is_empty();
        let to_write = item.clone();
        let ids = Arc::clone(&group_ids);
        let states_with_files = history_attachments.clone();
        let outcome = db
            .write(move |tx| {
                write_item(tx, &to_write, &ids, &states_with_files, !has_current)
                    .map_err(Into::into)
            })
            .await?;
        ledger.items.push(outcome.id.clone());
        ledger.binaries.extend(outcome.new_binaries);
        let path = folder_path(model, item.group_ref.as_deref());
        let title = item.title.clone().unwrap_or_default();
        for problem in item.problems.iter().chain(outcome.problems.iter()) {
            report.add(Some(&outcome.id), &title, &path, problem);
        }
        report.imported += 1;
        report.passkeys += outcome.passkeys;
        if item.trashed {
            report.trashed += 1;
        }
        report.history_states += item.history.len() as u32;
        for (files, snapshot_id) in history_attachments.into_iter().zip(&outcome.state_ids) {
            for file in files {
                jobs.push(Job {
                    item_id: outcome.id.clone(),
                    file_name: file.file_name,
                    bytes: file.bytes,
                    snapshot_id: Some(snapshot_id.clone()),
                    last_current: false,
                });
            }
        }
        let count = attachments.len();
        for (position, file) in attachments.into_iter().enumerate() {
            jobs.push(Job {
                item_id: outcome.id.clone(),
                file_name: file.file_name,
                bytes: file.bytes,
                snapshot_id: None,
                last_current: position + 1 == count,
            });
        }
        done += 1;
        progress(done, Phase::Items);
    }

    // Tag colours, passkeys of no entry and generator presets, in one write.
    check(control, Step::Extras)?;
    let extras = Extras {
        tag_colors: std::mem::take(&mut model.tag_colors),
        passkeys: std::mem::take(&mut model.passkeys),
        presets: std::mem::take(&mut model.presets),
    };
    let outcome = db
        .write(move |tx| apply_extras::write(tx, &extras).map_err(Into::into))
        .await?;
    report.passkeys += outcome.passkeys.len() as u32;
    ledger.passkeys = outcome.passkeys;
    ledger.presets = outcome.presets;
    ledger.tag_colors = outcome.tag_colors;
    for problem in &outcome.problems {
        report.add(None, "", "", problem);
    }

    // Attachments, each in a write of its own.
    for (position, job) in jobs.into_iter().enumerate() {
        check(control, Step::Attachment(position))?;
        if job.bytes.len() as u64 > ATTACHMENT_LIMIT_BYTES {
            // The parsers already drop these; this keeps the limit even for a model built by hand.
            return Err(HaexError::PasswordsAttachmentTooLarge {
                bytes: job.bytes.len() as u64,
                limit: ATTACHMENT_LIMIT_BYTES,
            });
        }
        let inserted = db
            .write(move |tx| write_attachment(tx, &job).map_err(Into::into))
            .await?;
        if let Some(hash) = inserted {
            ledger.binaries.push(hash);
        }
        report.attachments += 1;
        done += 1;
        progress(done, Phase::Attachments);
    }
    for problem in &model.source_problems {
        report.add(None, "", "", problem);
    }
    Ok(report.finish())
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
