//! Transfers of the file browser (spec 044 FR-018 to FR-026, data-model.md `Transfer`): copy, move
//! and delete run on the blocking pool as tracked work of the vault session, each with its own
//! token below the gate's, so closing the vault cancels them (FR-026, ADR 0003). The window follows
//! a transfer through a [`Channel`] and answers a name conflict with [`TransferManager::answer`].

pub(crate) mod entries;
pub mod interrupted;
pub mod local;
mod pause;
pub mod remote;
mod remote_plan;
mod remote_plan_encrypted;
mod reserved;
pub mod sync_copy;

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::files::storage_source::StorageFiles;
use crate::files::{FilesError, FilesErrorCode};
use crate::locks::lock_or_recover;
use crate::vault_gate::{VaultDb, VaultGate};
use interrupted::Interrupted;
use local::{Job, Outcome, Removal, Totals};
use pause::Pause;
use remote::{Keep, Plan, RemoteJob, Side};
pub use reserved::Reserved;

mod execution;
mod work;

use execution::{confirm_leaving, delete_on_storage, no_transfer, with_hooks};
pub use execution::{platform_removal, same_device};
pub use remote_plan_encrypted::encrypted_below;
use work::Work;

/// What a transfer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum TransferOp {
    Copy,
    Move,
    Delete,
}

/// The answer to a name that is taken at the target (FR-021).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum ConflictChoice {
    Replace,
    KeepBoth,
    Skip,
}

/// The answer to files leaving an encrypted folder for an ordinary folder of a storage (spec 048
/// FR-019).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum LeaveChoice {
    Proceed,
    Cancel,
}

/// What the window answers a waiting transfer: a taken name or files leaving encryption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(untagged)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum TransferAnswer {
    Name(ConflictChoice),
    Leave(LeaveChoice),
}

/// How many files leave an encrypted folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Leaving {
    #[ts(type = "number")]
    pub count: u64,
}

/// How far a transfer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct TransferProgress {
    #[ts(type = "number")]
    pub items_done: u64,
    #[ts(type = "number")]
    pub items_total: u64,
    #[ts(type = "number")]
    pub bytes_done: u64,
    #[ts(type = "number")]
    pub bytes_total: u64,
}

/// What the window hears of a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum TransferEvent {
    Progress {
        progress: TransferProgress,
    },
    /// A name is taken; the transfer waits for [`TransferManager::answer`].
    Conflict {
        name: String,
    },
    /// Files of an encrypted folder go into an ordinary folder of a storage, where they lie
    /// unencrypted; before it starts the transfer waits for `proceed` or `cancel` (spec 048
    /// FR-019). The window sees it as a `conflict` with `leavesEncryption`.
    #[serde(rename = "conflict")]
    LeavesEncryption {
        #[serde(rename = "leavesEncryption")]
        leaves_encryption: Leaving,
    },
    /// The transfer was paused or goes on ([`TransferManager::pause`]).
    Paused {
        paused: bool,
    },
    /// The device it copies from is out of reach; the transfer waits and goes on by itself (spec 125
    /// FR-012).
    Waiting {
        waiting: bool,
    },
    /// The source cannot go on safely after a break, so the file started again from zero (spec 125
    /// FR-013).
    Restarted,
    Done,
    Cancelled,
    /// May start again with [`TransferManager::retry`].
    Failed {
        error: FilesError,
    },
}

/// How often progress goes to the window at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// How often a transfer waiting for an answer looks whether it was cancelled.
const ANSWER_POLL: Duration = Duration::from_millis(100);

/// A transfer the manager knows: running, or failed and able to start again.
struct Known {
    work: Work,
    channel: Channel<TransferEvent>,
    cancel: CancellationToken,
    pause: Pause,
    answers: Sender<(TransferAnswer, bool)>,
    /// The user cancelled it, which the token below the gate's does not tell from a closing vault.
    given_up: CancellationToken,
    /// It has failed and waits for a retry; its worker does nothing more with it.
    failed: bool,
    /// Turns true when its worker has ended (also when it failed and waits for a retry).
    done: Ended,
}

type Ended = tokio::sync::watch::Receiver<bool>;

impl Known {
    fn give_up(&self) {
        self.given_up.cancel();
        self.cancel.cancel();
    }
}

/// Where a copy from another device is noted, so it can go on after the vault was closed (spec 125
/// US4). It lives only as long as the worker: the manager must not hold the vault's database.
pub struct KeptIn {
    pub db: VaultDb,
    pub device: uuid::Uuid,
}

/// The transfers of this session; a Tauri managed state.
#[derive(Clone, Default)]
pub struct TransferManager {
    known: Arc<Mutex<HashMap<String, Known>>>,
    /// The interrupted copies something acts on.
    reserved: reserved::Ids,
}

impl TransferManager {
    fn known(&self) -> MutexGuard<'_, HashMap<String, Known>> {
        lock_or_recover(&self.known)
    }

    /// Starts a prepared job on this device; returns its id.
    pub fn start(
        &self,
        gate: &VaultGate,
        job: Job,
        totals: Totals,
        removal: Removal,
        channel: Channel<TransferEvent>,
    ) -> Result<String, FilesError> {
        let id = uuid::Uuid::new_v4().to_string();
        let work = Work::Local {
            job,
            totals,
            removal,
            written: Default::default(),
        };
        self.launch(gate, &id, work, channel, None, None)?;
        Ok(id)
    }

    /// Deletes `paths` of a storage for good; returns the transfer's id.
    pub fn start_storage_delete(
        &self,
        gate: &VaultGate,
        files: StorageFiles,
        paths: Vec<String>,
        channel: Channel<TransferEvent>,
    ) -> Result<String, FilesError> {
        let id = uuid::Uuid::new_v4().to_string();
        let work = Work::StorageDelete {
            files: Arc::new(files),
            paths,
        };
        self.launch(gate, &id, work, channel, None, None)?;
        Ok(id)
    }

    /// Starts a prepared transfer across sources; returns its id. With `kept`, a copy from another
    /// device into a folder of this one can go on after the vault was closed.
    pub fn start_remote(
        &self,
        gate: &VaultGate,
        job: RemoteJob,
        plan: Plan,
        kept: Option<KeptIn>,
        channel: Channel<TransferEvent>,
    ) -> Result<String, FilesError> {
        let id = uuid::Uuid::new_v4().to_string();
        let work = Work::Remote {
            job,
            plan: Arc::new(plan),
        };
        self.launch(gate, &id, work, channel, kept, None)?;
        Ok(id)
    }

    /// Goes on with a copy an earlier session began, under its id; `from` reaches its source and
    /// `target` is its folder, checked again.
    pub fn go_on(
        &self,
        gate: &VaultGate,
        copy: Interrupted,
        from: StorageFiles,
        target: String,
        kept: KeptIn,
        channel: Channel<TransferEvent>,
    ) -> Result<String, FilesError> {
        let work = Work::Remote {
            job: RemoteJob {
                op: TransferOp::Copy,
                from: Side::Storage(Arc::new(from)),
                sources: Vec::new(),
                to: Side::Device,
                target,
                known_free: false,
            },
            plan: Arc::new(Plan::of_items(copy.items)),
        };
        self.launch(gate, &copy.id, work, channel, Some(kept), None)?;
        Ok(copy.id)
    }

    /// Whether the transfer `id` is one of this session.
    pub fn knows(&self, id: &str) -> bool {
        self.known().contains_key(id)
    }

    /// Starts `work` as the transfer `id`; with `again`, the `done` of a failed one, only
    /// while that one is still known: a newer transfer can have its id.
    fn launch(
        &self,
        gate: &VaultGate,
        id: &str,
        work: Work,
        channel: Channel<TransferEvent>,
        kept: Option<KeptIn>,
        again: Option<Ended>,
    ) -> Result<(), FilesError> {
        let cancel = gate.token().child_token();
        let pause = Pause::default();
        let (answers, answered) = mpsc::channel();
        let (ended, done) = tokio::sync::watch::channel(false);
        let given_up = CancellationToken::new();
        let mut known = self.known();
        let found = known.get(id);
        let same = |old: &Ended| found.is_some_and(|job| job.done.same_channel(old));
        // "Fortsetzen" or "Erneut versuchen" twice must not write one part file from two workers.
        match found {
            Some(job) if !job.failed => {
                return Err(FilesError::new(
                    FilesErrorCode::Unsupported,
                    "the transfer is running already",
                ));
            }
            _ if !again.as_ref().is_none_or(same) => return Err(no_transfer()),
            _ => {}
        }
        known.insert(
            id.to_owned(),
            Known {
                work: work.clone(),
                channel: channel.clone(),
                cancel: cancel.clone(),
                pause: pause.clone(),
                answers,
                given_up: given_up.clone(),
                failed: false,
                done,
            },
        );
        drop(known);
        let keep = kept.map(|kept| Keep {
            db: kept.db,
            device: kept.device,
            id: id.to_owned(),
            closing: gate.token(),
            given_up,
        });
        let manager = self.clone();
        let owned_id = id.to_owned();
        let spawned = match work {
            Work::Local {
                job,
                totals,
                removal,
                written,
            } => gate
                .spawn_blocking(move || {
                    let outcome =
                        with_hooks(removal, &cancel, &pause, &channel, &answered, |hooks| {
                            local::run_keeping(&job, &totals, hooks, &written)
                        });
                    manager.finish(&owned_id, outcome, &channel);
                    ended.send_replace(true);
                })
                .map(drop),
            Work::Remote { job, plan } => gate
                .spawn_blocking(move || {
                    let handle = tokio::runtime::Handle::current();
                    let send = |event| drop(channel.send(event));
                    let outcome = if confirm_leaving(&plan, &cancel, &send, &answered) {
                        with_hooks(
                            Removal::Permanent,
                            &cancel,
                            &pause,
                            &channel,
                            &answered,
                            |hooks| {
                                let retries = &remote::RETRIES;
                                remote::run_kept(&job, &plan, &handle, retries, hooks, keep)
                            },
                        )
                    } else {
                        Outcome::Cancelled
                    };
                    manager.finish(&owned_id, outcome, &channel);
                    ended.send_replace(true);
                })
                .map(drop),
            Work::StorageDelete { files, paths } => gate
                .spawn(async move {
                    let outcome = delete_on_storage(&files, &paths, &cancel, &channel).await;
                    manager.finish(&owned_id, outcome, &channel);
                    ended.send_replace(true);
                })
                .map(drop),
        };
        if let Err(error) = spawned {
            self.known().remove(id);
            log::warn!("files: a transfer could not start: {error}");
            return Err(FilesError::new(
                FilesErrorCode::Unsupported,
                "the vault is closing",
            ));
        }
        Ok(())
    }

    /// Reports the end; a failed transfer stays known for [`Self::retry`] unless it was cancelled.
    fn finish(&self, id: &str, outcome: Outcome, channel: &Channel<TransferEvent>) {
        let event = match outcome {
            Outcome::Done => TransferEvent::Done,
            Outcome::Cancelled => TransferEvent::Cancelled,
            Outcome::Failed(error) => TransferEvent::Failed { error },
        };
        let mut known = self.known();
        let failed = matches!(event, TransferEvent::Failed { .. });
        match known.get_mut(id) {
            Some(job) if failed && !job.cancel.is_cancelled() => job.failed = true,
            _ => {
                known.remove(id);
            }
        }
        drop(known);
        let _ = channel.send(event);
    }

    /// Answers the question a transfer waits on.
    pub fn answer(&self, id: &str, choice: TransferAnswer, for_all: bool) {
        if let Some(known) = self.known().get(id) {
            let _ = known.answers.send((choice, for_all));
        }
    }

    /// Cancels a running transfer, or forgets a failed one. A running one stays known until its
    /// worker has ended, so [`Self::cancel_touching`] can wait for it.
    pub fn cancel(&self, id: &str) {
        let mut known = self.known();
        let Some(job) = known.get(id) else { return };
        if job.failed {
            known.remove(id);
        } else {
            job.give_up();
        }
    }

    /// The running transfers that read or write this device at or below `prefix` (spec 064
    /// FR-010).
    pub fn touching(&self, prefix: &Path) -> Vec<String> {
        self.known()
            .iter()
            .filter(|(_, job)| !*job.done.borrow() && job.work.touches(prefix))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Cancels the running transfers at or below `prefix` and waits until their workers have
    /// ended, so none holds a file of a drive that is released next; returns how many.
    pub async fn cancel_touching(&self, prefix: &Path) -> usize {
        let ending: Vec<_> = self
            .known()
            .values()
            .filter(|job| !*job.done.borrow() && job.work.touches(prefix))
            .map(|job| {
                job.give_up();
                job.done.clone()
            })
            .collect();
        let count = ending.len();
        for mut done in ending {
            // An error means the worker is gone without a word (it panicked): ended as well.
            let _ = done.wait_for(|ended| *ended).await;
        }
        count
    }

    /// Holds a running transfer between two chunks, or lets it go on; tells the window.
    pub fn pause(&self, id: &str, paused: bool) {
        if let Some(known) = self.known().get(id) {
            if known.work.op() == TransferOp::Delete {
                return;
            }
            known.pause.set(paused);
            let _ = known.channel.send(TransferEvent::Paused { paused });
        }
    }

    /// Starts a failed transfer again with the same job and channel. It stays known all along, so
    /// nothing else can take its copy in between.
    pub fn retry(
        &self,
        gate: &VaultGate,
        id: &str,
        kept: Option<KeptIn>,
    ) -> Result<(), FilesError> {
        let known = self
            .known()
            .get(id)
            .map(|job| (job.work.clone(), job.channel.clone(), job.done.clone()));
        let (work, channel, failed) = known.ok_or_else(no_transfer)?;
        self.launch(gate, id, work, channel, kept, Some(failed))
    }
}

#[cfg(test)]
#[path = "pause_tests.rs"]
mod pause_tests;

#[cfg(test)]
#[path = "release_tests.rs"]
mod release_tests;
