//! What the person configures at the host (spec 114 FR-006, FR-015): which controllers it obeys,
//! which projects it knows by identity, how long a `start` may be valid and how many sessions may
//! run at once. The skew tolerance is not here: it belongs to the store and is fixed when the store
//! is created (data-model.md).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::agent_host::protocol::limits::DEFAULT_START_VALIDITY_MS;
use crate::agent_host::protocol::seal::PeerKey;
use crate::agent_host::protocol::validity::Policy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostConfig {
    controllers: HashSet<PeerKey>,
    projects: HashMap<String, PathBuf>,
    start_validity_ms: i64,
    max_parallel_sessions: usize,
}

impl HostConfig {
    /// A host that accepts nobody and knows no project, with the default start validity.
    pub fn new(max_parallel_sessions: usize) -> Self {
        Self {
            controllers: HashSet::new(),
            projects: HashMap::new(),
            start_validity_ms: DEFAULT_START_VALIDITY_MS,
            max_parallel_sessions,
        }
    }

    pub fn accept_controller(mut self, key: PeerKey) -> Self {
        self.controllers.insert(key);
        self
    }

    /// Maps a project identity (never a path, research R9) to its folder on this machine.
    pub fn with_project(mut self, identity: impl Into<String>, folder: impl Into<PathBuf>) -> Self {
        self.projects.insert(identity.into(), folder.into());
        self
    }

    pub fn with_start_validity_ms(mut self, start_validity_ms: i64) -> Self {
        self.start_validity_ms = start_validity_ms;
        self
    }

    pub fn is_accepted(&self, sender: &PeerKey) -> bool {
        self.controllers.contains(sender)
    }

    /// The accepted controllers, in no particular order.
    pub fn controllers(&self) -> impl Iterator<Item = &PeerKey> {
        self.controllers.iter()
    }

    /// The folder of a project identity; `None` for one this host does not know.
    pub fn project_dir(&self, identity: &str) -> Option<&Path> {
        self.projects.get(identity).map(PathBuf::as_path)
    }

    pub fn start_validity_ms(&self) -> i64 {
        self.start_validity_ms
    }

    pub fn max_parallel_sessions(&self) -> usize {
        self.max_parallel_sessions
    }

    /// The validity rules for a store created with `skew_tolerance_ms`.
    pub fn policy(&self, skew_tolerance_ms: i64) -> Policy {
        Policy {
            start_validity_ms: self.start_validity_ms,
            skew_tolerance_ms,
        }
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
