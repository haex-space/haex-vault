//! What a transfer does on this device and which paths it reads or writes, so a delete can wait for or cancel the transfers touching it.

use super::local::{Job, Removal, Totals};
use super::remote::{Plan, RemoteJob, Side};
use super::TransferOp;
use crate::files::storage_source::StorageFiles;
use std::path::Path;
use std::sync::Arc;

/// What a transfer does.
#[derive(Clone)]
pub(super) enum Work {
    /// Copy, move or delete on this device (blocking).
    Local {
        job: Job,
        totals: Totals,
        removal: Removal,
    },
    /// Delete entries of a storage for good (spec 044 US5, FR-023; asked for in the window).
    StorageDelete {
        files: Arc<StorageFiles>,
        paths: Vec<String>,
    },
    /// Copy or move between sources (spec 044 US5): up, down, within or between storages.
    Remote { job: RemoteJob, plan: Arc<Plan> },
}

impl Work {
    pub(super) fn op(&self) -> TransferOp {
        match self {
            Self::Local { job, .. } => job.op,
            Self::StorageDelete { .. } => TransferOp::Delete,
            Self::Remote { job, .. } => job.op,
        }
    }

    /// Whether it reads or writes this device at or below `prefix` (spec 064 FR-010).
    pub(super) fn touches(&self, prefix: &Path) -> bool {
        match self {
            Self::Local { job, .. } => local_touches(job, prefix),
            Self::StorageDelete { .. } => false,
            Self::Remote { job, .. } => remote_touches(job, prefix),
        }
    }
}

pub(super) fn local_touches(job: &Job, prefix: &Path) -> bool {
    job.sources
        .iter()
        .chain(&job.target)
        .any(|path| path.starts_with(prefix))
}

/// Only the device ends count: a storage's window paths are not paths of this device.
pub(super) fn remote_touches(job: &RemoteJob, prefix: &Path) -> bool {
    let under = |path: &str| Path::new(path).starts_with(prefix);
    (matches!(job.from, Side::Device) && job.sources.iter().any(|path| under(path)))
        || (matches!(job.to, Side::Device) && under(&job.target))
}
