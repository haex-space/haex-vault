//! The jobs of extension frames that are running (spec 055 R1, R9, FR-028): in memory only, one
//! record per running job, removed the moment the job ends. A record holds what is needed to
//! cancel the job and to enforce its limits, never what the job is about: no provenance, no
//! result, no input.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::limits::MAX_ACTIVE_JOBS_PER_FRAME;
use crate::extensions::background::{Activity, ActivityKind, Changed};
use crate::passwords::clock::unix_millis;

pub(crate) type JobId = Uuid;

/// Who started a job: a frame of an extension. A job belongs to its frame alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct JobOwner {
    pub extension_id: Uuid,
    pub frame: String,
}

/// A running job. It exists in the registry only while it runs.
#[derive(Debug, Clone)]
pub(crate) struct JobRecord {
    pub id: JobId,
    pub owner: JobOwner,
    pub cancel: CancellationToken,
    /// After this moment the job is over time: its run ends it and reports `timeout`.
    pub deadline: Instant,
    /// Milliseconds since the Unix epoch, for the list of what runs.
    pub started_at: i64,
}

/// The frame already runs [`MAX_ACTIVE_JOBS_PER_FRAME`] jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooManyJobs;

#[derive(Clone, Default)]
pub(crate) struct JobRegistry {
    records: Arc<Mutex<HashMap<JobId, JobRecord>>>,
    /// Told after every start and end, with the lock released.
    pub(crate) changed: Changed,
}

fn lock(records: &Mutex<HashMap<JobId, JobRecord>>) -> MutexGuard<'_, HashMap<JobId, JobRecord>> {
    records.lock().unwrap_or_else(PoisonError::into_inner)
}

impl JobRegistry {
    /// Registers a job of `owner` that may run for `timeout`.
    pub(crate) fn start(
        &self,
        owner: JobOwner,
        timeout: Duration,
    ) -> Result<JobRecord, TooManyJobs> {
        let extension_id = owner.extension_id;
        let record = {
            let mut records = lock(&self.records);
            let running = records
                .values()
                .filter(|record| record.owner == owner)
                .count();
            if running >= MAX_ACTIVE_JOBS_PER_FRAME {
                return Err(TooManyJobs);
            }
            let record = JobRecord {
                id: Uuid::new_v4(),
                owner,
                cancel: CancellationToken::new(),
                deadline: Instant::now() + timeout,
                started_at: unix_millis(SystemTime::now()),
            };
            records.insert(record.id, record.clone());
            record
        };
        self.changed.notify(extension_id);
        Ok(record)
    }

    pub(crate) fn get(&self, id: JobId) -> Option<JobRecord> {
        lock(&self.records).get(&id).cloned()
    }

    /// Every running job as an item of the list of what runs; jobs always end with their frame,
    /// so none is keepable.
    pub(crate) fn activity(&self) -> Vec<(Uuid, Activity)> {
        lock(&self.records)
            .values()
            .map(|record| {
                (
                    record.owner.extension_id,
                    Activity {
                        kind: ActivityKind::ModelJob,
                        id: record.id.to_string(),
                        started_at: record.started_at,
                        keepable: false,
                    },
                )
            })
            .collect()
    }

    /// Removes a job that ended on its own, after its completion event went out. `false` when it
    /// is gone already (cancelled or over time first): then somebody else reports its end.
    pub(crate) fn finish(&self, id: JobId) -> bool {
        let removed = lock(&self.records).remove(&id);
        let found = removed.is_some();
        if let Some(record) = removed {
            self.changed.notify(record.owner.extension_id);
        }
        found
    }

    /// Cancels a job of `owner`: its token fires and the record is gone. `false` for a job that
    /// does not exist or belongs to another owner; a second cancel is `false`.
    pub(crate) fn cancel(&self, id: JobId, owner: &JobOwner) -> bool {
        let removed = {
            let mut records = lock(&self.records);
            if records.get(&id).is_none_or(|record| &record.owner != owner) {
                return false;
            }
            records.remove(&id)
        };
        let found = removed.is_some();
        if let Some(record) = removed {
            record.cancel.cancel();
            self.changed.notify(owner.extension_id);
        }
        found
    }

    /// Cancels the job `id` of `extension_id` whichever of its frames started it; `false` for a
    /// job that is gone or another extension's.
    pub(crate) fn cancel_of_extension(&self, id: JobId, extension_id: Uuid) -> bool {
        let owner = lock(&self.records)
            .get(&id)
            .filter(|record| record.owner.extension_id == extension_id)
            .map(|record| record.owner.clone());
        owner.is_some_and(|owner| self.cancel(id, &owner))
    }

    /// Cancels every job: the vault closes, and no run may keep it open (a run reads the grants
    /// between its steps). Returns how many.
    pub(crate) fn cancel_all(&self) -> usize {
        let drained: Vec<JobRecord> = lock(&self.records).drain().map(|(_, r)| r).collect();
        let count = drained.len();
        let mut owners: Vec<Uuid> = drained.iter().map(|r| r.owner.extension_id).collect();
        for record in drained {
            record.cancel.cancel();
        }
        owners.sort_unstable();
        owners.dedup();
        for owner in owners {
            self.changed.notify(owner);
        }
        count
    }

    /// Cancels every job of `owner` (its frame closed or loaded another page). Returns how many.
    pub(crate) fn cancel_owned_by(&self, owner: &JobOwner) -> usize {
        let removed: Vec<JobRecord> = {
            let mut records = lock(&self.records);
            let ids: Vec<JobId> = records
                .values()
                .filter(|record| &record.owner == owner)
                .map(|record| record.id)
                .collect();
            ids.iter().filter_map(|id| records.remove(id)).collect()
        };
        for record in &removed {
            record.cancel.cancel();
        }
        if !removed.is_empty() {
            self.changed.notify(owner.extension_id);
        }
        removed.len()
    }
}
