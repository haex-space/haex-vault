//! The gate of a local model's load (spec 113, research R1): reads which checks are missing for the
//! file that was loaded, and when some are, runs them and writes each result the moment its check
//! finishes. The load calls [`pending`] and [`run`] before it tells the chat the model is ready.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::run::{end_line, run_checks, Limits, RowSink, RunContext};
use super::store::{self, Check, CheckRow, Versions};
use super::{ModelCheckState, CHECK_SUITE_VERSION, SUITE};
use crate::adapters::ProviderAdapter;
use crate::chat::events::EVENT_MODEL_CHECKS_UPDATED;
use crate::llm::llamacpp::formats::OUTPUT_SUPPORT_VERSION;
use crate::models::hash::sha256_file;
use crate::state::AppState;
use crate::storage::models as models_store;

/// What a model's load has to wait for: the device and the hash of the file the results belong to,
/// and the checks that have no result that holds.
pub struct Pending {
    device: Uuid,
    file_sha256: String,
    missing: Vec<Check>,
}

/// The two versions a result holds under in this build.
pub fn versions() -> Versions {
    Versions {
        suite: CHECK_SUITE_VERSION,
        support: OUTPUT_SUPPORT_VERSION,
    }
}

/// The checks of this build that `rows` leave open for the loaded file with `file_sha256`.
pub fn missing_checks(rows: &[CheckRow], file_sha256: &str) -> Vec<Check> {
    store::missing(rows, &SUITE, file_sha256, versions())
}

/// The SHA-256 of the file the engine loaded. `verified_registry_sha` is the registry hash when this
/// load has just checked the file against it, so it is the file's own hash and needs no second read of
/// gigabytes; without it (an override load, or a registry hash that is `NULL`) the file is hashed here.
/// Never reads or writes the registry.
pub async fn loaded_sha256(path: &Path, verified_registry_sha: Option<&str>) -> Option<String> {
    if let Some(sha) = verified_registry_sha {
        return Some(sha.to_owned());
    }
    let owned = path.to_path_buf();
    match tokio::task::spawn_blocking(move || sha256_file(&owned)).await {
        Ok(Ok(sha)) => Some(sha),
        Ok(Err(error)) => {
            log::warn!("model checks: the loaded file could not be hashed: {error}");
            None
        }
        Err(error) => {
            log::warn!("model checks: the hashing task failed: {error}");
            None
        }
    }
}

/// What the load of `model_id` has to run, or `None` when every check holds for the loaded file: the
/// model is offered without a wait (FR-018). A vault that cannot be read, or a file that cannot be
/// hashed, is no reason to keep a model from the person. `loaded_path` is the file the engine loaded;
/// `integrity_override` says the load skipped the registry's integrity check.
pub async fn pending(
    app: &AppHandle,
    model_id: &str,
    loaded_path: Option<&Path>,
    integrity_override: bool,
) -> Option<Pending> {
    let path = loaded_path?;
    let db = app.state::<AppState>().database().ok()?;
    let device = db.device_id();
    let id = model_id.to_owned();
    let read = db
        .read(move |r| {
            let registry = models_store::get_model(r, &id)?.and_then(|model| model.file_sha256);
            Ok((registry, store::rows(r, device, &id)?))
        })
        .await;
    let (registry, rows) = match read {
        Ok(read) => read,
        Err(error) => {
            log::warn!("model checks of {model_id} not started: {error}");
            return None;
        }
    };
    let verified = if integrity_override {
        None
    } else {
        registry.as_deref()
    };
    let file_sha256 = loaded_sha256(path, verified).await?;
    let missing = missing_checks(&rows, &file_sha256);
    (!missing.is_empty()).then_some(Pending {
        device,
        file_sha256,
        missing,
    })
}

/// Writes each finished check to the vault as it comes.
struct DbSink {
    app: AppHandle,
    device: Uuid,
    written: AtomicUsize,
    any: AtomicBool,
}

#[async_trait]
impl RowSink for DbSink {
    async fn put(&self, row: CheckRow) {
        let Ok(db) = self.app.state::<AppState>().database() else {
            return;
        };
        let (model, check, device) = (row.model_id.clone(), row.check, self.device);
        match db.write(move |tx| store::write_row(tx, device, &row)).await {
            Ok(()) => {
                self.written.fetch_add(1, Ordering::Relaxed);
                self.any.store(true, Ordering::Relaxed);
            }
            Err(error) => log::warn!(
                "model check {} of {model} not stored: {error}",
                check.as_str()
            ),
        }
    }
}

/// Runs the missing checks of `pending` against the loaded model. Ends when every check has a result,
/// when the person skips, when the budget is used up, or when the vault closes (the future is dropped
/// by the vault's gate; what finished is already written).
pub async fn run(
    app: &AppHandle,
    model_id: &str,
    pending: Pending,
    adapter: Arc<dyn ProviderAdapter>,
) {
    let skip = match app.try_state::<ModelCheckState>() {
        Some(state) => state.begin(),
        None => CancellationToken::new(),
    };
    let sink = DbSink {
        app: app.clone(),
        device: pending.device,
        written: AtomicUsize::new(0),
        any: AtomicBool::new(false),
    };
    let ctx = RunContext {
        model_id,
        file_sha256: &pending.file_sha256,
        versions: versions(),
        format: adapter.output_format(),
    };
    let end = run_checks(
        adapter.as_ref(),
        &ctx,
        &pending.missing,
        &sink,
        &skip,
        Limits::PRODUCTION,
    )
    .await;
    if let Some(state) = app.try_state::<ModelCheckState>() {
        state.end();
    }
    let written = sink.written.load(Ordering::Relaxed);
    if let Some(line) = end_line(
        model_id,
        end,
        written,
        pending.missing.len().saturating_sub(written),
    ) {
        log::info!("{line}");
    }
    if sink.any.load(Ordering::Relaxed) {
        let _ = app.emit(
            EVENT_MODEL_CHECKS_UPDATED,
            serde_json::json!({ "modelId": model_id }),
        );
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod gate_tests;
