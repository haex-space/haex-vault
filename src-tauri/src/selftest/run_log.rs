//! What a run does to the diagnostic log (spec 111 R9, FR-014): it raises the level to verbose for
//! its duration and puts it back at the end. There is no second log: the steps of a run write to
//! the one sink, with target `selftest` and the run id in the line.

use async_trait::async_trait;

use crate::diagnostic_log::level::LogLevel;
use crate::diagnostic_log::{commands::switch_level, status, Emitter};
use crate::error::Result;
use crate::vault_gate::{VaultDb, VaultGate};

/// The target of the lines a run writes.
pub const TARGET: &str = "selftest";

/// The prefix of a line of a run: `selftest[run=<id>]`.
pub fn tag(run_id: &str) -> String {
    format!("selftest[run={run_id}]")
}

/// Reads and changes the level of the diagnostic log.
#[async_trait]
pub trait LogLevelControl: Send + Sync {
    fn current(&self) -> LogLevel;
    async fn set(&self, level: LogLevel) -> Result<()>;
}

/// The level of the log of the open vault, changed the way the setting changes it.
pub struct DiagnosticLevel {
    db: VaultDb,
    gate: VaultGate,
    emit: Emitter,
}

impl DiagnosticLevel {
    pub fn new(db: VaultDb, gate: VaultGate, emit: Emitter) -> Self {
        Self { db, gate, emit }
    }
}

#[async_trait]
impl LogLevelControl for DiagnosticLevel {
    fn current(&self) -> LogLevel {
        status().level
    }

    async fn set(&self, level: LogLevel) -> Result<()> {
        switch_level(&self.db, &self.gate, level, &self.emit)
            .await
            .map(|_| ())
    }
}
