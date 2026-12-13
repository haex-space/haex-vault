//! The run host of a real vault: results go to the `_no_sync` tables and the page is told through
//! `emit` (spec 111 `contracts/commands.md`, events `selftest://progress` and `selftest://state`).

use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use super::eligibility::{self, Eligibility};
use super::runner::RunHost;
use super::store::{self, NewRun, ResultRow, RunEnd};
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
    emit: Emit,
}

impl VaultHost {
    pub fn new(db: VaultDb, device: Uuid, emit: Emit) -> Self {
        Self { db, device, emit }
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
        self.db
            .read(move |q| {
                let developer_mode = dev::mode(q, device)?;
                eligibility::check(q, developer_mode)
            })
            .await
    }

    async fn begin(&self, run: &NewRun) -> Result<()> {
        let new = run.clone();
        self.db.write(move |tx| store::insert_run(tx, &new)).await?;
        (self.emit)(HostEvent::State {
            run_id: run.run_id.clone(),
            state: "running".to_owned(),
        });
        Ok(())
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

    async fn finish(&self, run_id: &str, end: &RunEnd) -> Result<()> {
        let (id, stored) = (run_id.to_owned(), end.clone());
        self.db
            .write(move |tx| store::finish_run(tx, &id, &stored))
            .await?;
        (self.emit)(HostEvent::State {
            run_id: run_id.to_owned(),
            state: end.state.clone(),
        });
        Ok(())
    }
}
