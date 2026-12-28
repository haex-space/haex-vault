//! What a transfer does on this device and which paths it reads or writes, so a delete can wait for or cancel the transfers touching it.

use super::entries::Written;
use super::local::{Job, Removal, Totals};
use super::remote::{Plan, RemoteJob, Side};
use super::TransferOp;
use crate::files::storage_source::StorageFiles;
use crate::remote_storage::Protocol;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a transfer does.
#[derive(Clone)]
pub(super) enum Work {
    /// Copy, move or delete on this device (blocking).
    Local {
        job: Job,
        totals: Totals,
        removal: Removal,
        /// What its tries wrote.
        written: Written,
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
            Self::StorageDelete { files, paths } => paths
                .iter()
                .filter_map(|view| device_path(files, view))
                .any(|path| path.starts_with(prefix)),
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

/// Where `view` of a storage lies on this device, when the storage is a folder of this device
/// (an encrypted folder here is written as one).
fn device_path(files: &StorageFiles, view: &str) -> Option<PathBuf> {
    let location = &files.access().location;
    (location.protocol == Protocol::Local).then(|| {
        let mut path = PathBuf::from(&location.bucket);
        path.extend(view.split('/').filter(|part| !part.is_empty()));
        path
    })
}

/// Only the device ends count: another storage's window paths are not paths of this device.
pub(super) fn remote_touches(job: &RemoteJob, prefix: &Path) -> bool {
    let under = |side: &Side, path: &str| match side {
        Side::Device => Path::new(path).starts_with(prefix),
        Side::Storage(files) => {
            device_path(files, path).is_some_and(|path| path.starts_with(prefix))
        }
    };
    job.sources.iter().any(|path| under(&job.from, path)) || under(&job.to, &job.target)
}
