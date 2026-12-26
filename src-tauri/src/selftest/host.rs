//! The run host of a real vault: results go to the `_no_sync` tables and the page is told through
//! `emit` (spec 111 `contracts/commands.md`, events `selftest://progress` and `selftest://state`).

use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use super::declaration;
use super::eligibility::{self, Eligibility};
use super::guard::Running;
use super::report::Environment;
use super::run_log::{LogLevelControl, TARGET};
use super::runner::RunHost;
use super::store::{self, NewRun, ResultRow, RunEnd};
use super::sync_digest::{sync_digest, SyncDigest};
use crate::diagnostic_log::level::LogLevel;
use crate::error::Result;
use crate::extensions::dev;
use crate::vault_gate::VaultDb;

/// What the page is told about a run.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// One result as it arrives.
    Progress { run_id: String, row: Box<ResultRow> },
    /// A run started or ended; `state` is `running`, `done` or `stopped`.
    State { run_id: String, state: String },
}

/// Sends an event to the page.
pub type Emit = Arc<dyn Fn(HostEvent) + Send + Sync>;

pub struct VaultHost {
    db: VaultDb,
    device: Uuid,
    published_for_session: bool,
    classification_complete: bool,
    emit: Emit,
    level: Arc<dyn LogLevelControl>,
    /// What the device is; stored with the run when it ends.
    environment: Environment,
}

impl VaultHost {
    pub fn new(
        db: VaultDb,
        device: Uuid,
        published_for_session: bool,
        classification_complete: bool,
        emit: Emit,
        level: Arc<dyn LogLevelControl>,
        environment: Environment,
    ) -> Self {
        Self {
            db,
            device,
            published_for_session,
            classification_complete,
            emit,
            level,
            environment,
        }
    }

    /// Puts the log level back to what it was before the run, then forgets it. A level that was
    /// verbose already is left alone.
    async fn restore_level(&self) -> Result<()> {
        let state = self.db.read(|q| declaration::read_state(q)).await?;
        if state.level_before.as_deref().and_then(LogLevel::parse) == Some(LogLevel::Standard) {
            self.level.set(LogLevel::Standard).await?;
        }
        self.db.write(declaration::clear_active_run).await
    }

    async fn developer_mode_now(&self) -> Result<bool> {
        let device = self.device;
        self.db
            .read(move |q| dev::mode(q, device).map_err(Into::into))
            .await
    }
}

#[async_trait]
impl RunHost for VaultHost {
    async fn developer_mode(&self) -> bool {
        // A vault that cannot be read is no reason to go on: treat it as off.
        self.developer_mode_now().await.unwrap_or(false)
    }

    async fn eligibility(&self) -> Result<Eligibility> {
        let device = self.device;
        let published = self.published_for_session;
        let classified = self.classification_complete;
        self.db
            .read(move |q| {
                let developer_mode = dev::mode(q, device)?;
                eligibility::check_session(q, developer_mode, published, classified)
            })
            .await
    }

    async fn begin(&self, run: &NewRun) -> Result<()> {
        // A previous run may have been interrupted while the log level was being restored.
        // Never replace that recovery marker with the level observed now.
        let state = self.db.read(|q| declaration::read_state(q)).await?;
        if state.active_run.is_some() || state.level_before.is_some() {
            self.restore_level().await?;
        }
        let new = run.clone();
        let before = self.level.current();
        self.db
            .write(move |tx| {
                store::insert_run(tx, &new)?;
                declaration::mark_run_active(tx, &new.run_id, before.as_str())
            })
            .await?;
        if before != LogLevel::Verbose {
            // A log that cannot be raised costs the report its detail lines, not the run.
            if let Err(error) = self.level.set(LogLevel::Verbose).await {
                log::warn!(target: TARGET, "could not raise the log level: {error}");
            }
        }
        (self.emit)(HostEvent::State {
            run_id: run.run_id.clone(),
            state: "running".to_owned(),
        });
        Ok(())
    }

    async fn sync_digest(&self) -> Result<SyncDigest> {
        self.db.with_database(sync_digest).await
    }

    async fn record(&self, run_id: &str, row: &ResultRow) -> Result<()> {
        let (id, stored) = (run_id.to_owned(), row.clone());
        self.db
            .write(move |tx| store::insert_result(tx, &id, &stored))
            .await?;
        (self.emit)(HostEvent::Progress {
            run_id: run_id.to_owned(),
            row: Box::new(row.clone()),
        });
        Ok(())
    }

    async fn finish(&self, run_id: &str, end: &RunEnd, running: Running<'_>) -> Result<()> {
        let mut stored = end.clone();
        if stored.environment_json.is_none() {
            stored.environment_json = serde_json::to_string(&self.environment).ok();
        }
        let id = run_id.to_owned();
        let stored = self
            .db
            .write(move |tx| store::finish_run(tx, &id, &stored))
            .await;
        // Try both independent operations. A failed database write must not leave the log
        // verbose, and a failed restoration must not hide an already committed terminal state.
        let restored = self.restore_level().await;
        drop(running);
        if stored.is_ok() {
            (self.emit)(HostEvent::State {
                run_id: run_id.to_owned(),
                state: end.state.clone(),
            });
        }
        stored?;
        restored?;
        Ok(())
    }
}
