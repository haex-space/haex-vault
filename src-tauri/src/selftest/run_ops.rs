//! What the commands of the developer page do, apart from the Tauri glue (spec 111
//! `contracts/commands.md`): list the suites, admit and start a run, read and save a report, delete
//! a run. Kept free of the app handle so each can be tested on its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use ts_rs::TS;

use super::guard::RunGuard;
use super::report::{self, Environment, Report};
use super::runner::{self, RunHost, RunPlan};
use super::store;
use super::suite::Suite;
use super::KIND;
use crate::error::{HaexError, Result};
use crate::local_data::clear::{authorize, clear_rows, ClearEnv};
use crate::local_data::report::LocalDataReport;
use crate::vault_gate::VaultDb;

/// A check as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct CheckInfo {
    pub id: String,
    pub name: String,
    pub depends_on: Vec<String>,
}

/// A suite as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SuiteInfo {
    pub id: String,
    #[ts(type = "Array<import(\"./CheckInfo.js\").CheckInfo>")]
    pub checks: Vec<CheckInfo>,
}

/// The suites and their checks, for the page to offer.
pub fn suite_infos(suites: &[Suite]) -> Vec<SuiteInfo> {
    suites
        .iter()
        .map(|suite| SuiteInfo {
            id: suite.id.to_owned(),
            checks: suite
                .checks
                .iter()
                .map(|check| CheckInfo {
                    id: check.id.to_owned(),
                    name: check.name.to_owned(),
                    depends_on: check.depends_on.iter().map(|id| (*id).to_owned()).collect(),
                })
                .collect(),
        })
        .collect()
}

fn invalid(reason: String) -> HaexError {
    HaexError::InvalidInput { reason }
}

/// The suites the person chose, in the order of the app. An unknown id or an empty choice is
/// refused, so a start never runs something the page did not ask for.
pub fn select(suites: Vec<Suite>, ids: &[String]) -> Result<Vec<Suite>> {
    if ids.is_empty() {
        return Err(invalid("choose at least one suite".to_owned()));
    }
    if let Some(unknown) = ids
        .iter()
        .find(|id| !suites.iter().any(|suite| suite.id == id.as_str()))
    {
        return Err(invalid(format!("there is no suite {unknown}")));
    }
    Ok(suites
        .into_iter()
        .filter(|suite| ids.iter().any(|id| id == suite.id))
        .collect())
}

/// Admits a run, and when the gate and the guard let it in, runs it in the background. A refusal
/// comes back at once with its reason and writes nothing. `after` runs when the run has ended, off
/// the async threads (it removes the run's scratch folder).
pub async fn begin_run(
    host: Arc<dyn RunHost>,
    guard: &'static RunGuard,
    run_id: &str,
    vault_kind: &str,
    reference_device: bool,
    suites: Vec<Suite>,
    after: impl FnOnce() + Send + 'static,
) -> Result<()> {
    let running = runner::admit(&*host, guard, run_id).await?;
    let (run_id, vault_kind) = (run_id.to_owned(), vault_kind.to_owned());
    tokio::spawn(async move {
        let plan = RunPlan {
            run_id: run_id.clone(),
            vault_kind,
            suites: &suites,
            reference_device,
            extensions: &[],
        };
        if let Err(error) = runner::run(&*host, running, plan).await {
            log::warn!(target: super::run_log::TARGET, "{} failed: {error}", super::run_log::tag(&run_id));
        }
        let _ = tokio::task::spawn_blocking(after).await;
    });
    Ok(())
}

/// Deletes one run with its results, for good: the rows go, then the vault file is compacted so no
/// trace stays in its free pages (SC-014). Refused while a run is active. The diagnostic log is not
/// touched (FR-024).
pub fn delete_run(
    env: &ClearEnv<'_>,
    guard: &RunGuard,
    run_id: &str,
    reports: Option<&Path>,
) -> Result<LocalDataReport> {
    let _deleting = guard
        .begin("delete-run")
        .map_err(|_| HaexError::LocalDataBusy {
            kind_id: KIND.to_owned(),
            reason: "a self-test run or report operation is active".to_owned(),
        })?;
    if reports.is_some()
        && !run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(invalid("the run id is not a plain name".to_owned()));
    }
    let target = authorize(KIND)?;
    let report = clear_rows(env, &target, &|conn| store::delete_run_rows(conn, run_id))?;
    if let Some(folder) = reports {
        for extension in ["json", "txt"] {
            let path = folder.join(format!("{run_id}.{extension}"));
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(HaexError::Io {
                        reason: error.to_string(),
                    })
                }
            }
        }
    }
    Ok(report)
}

/// The report of a finished run: its rows, its environment and the log lines of its time.
pub async fn read_report(
    db: &VaultDb,
    log_folder: &Path,
    run_id: &str,
    current: &Environment,
) -> Result<Report> {
    let id = run_id.to_owned();
    let (run, results) = db
        .read(move |q| Ok((store::read_run(q, &id)?, store::read_results(q, &id)?)))
        .await?;
    let run = run.ok_or_else(|| invalid(format!("there is no run {run_id}")))?;
    let (folder, id) = (log_folder.to_path_buf(), run_id.to_owned());
    let (from, to) = (
        run.started_at_ms,
        run.ended_at_ms.unwrap_or(run.started_at_ms),
    );
    let lines = tokio::task::spawn_blocking(move || report::log_lines(&folder, &id, from, to))
        .await
        .map_err(|error| invalid(format!("the log could not be read: {error}")))?
        // A log that cannot be read is said in the report, not left out of it unseen.
        .unwrap_or_else(|error| vec![format!("the log could not be read: {error}")]);
    report::build(&run, &results, current, lines)
}

/// Writes `<run_id>.json` and `<run_id>.txt` into `folder`; returns the path of the JSON.
pub fn save_report(folder: &Path, report: &Report) -> Result<PathBuf> {
    if !report
        .run_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(invalid("the run id is not a plain name".to_owned()));
    }
    let io = |error: std::io::Error| HaexError::Io {
        reason: error.to_string(),
    };
    std::fs::create_dir_all(folder).map_err(io)?;
    let json = folder.join(format!("{}.json", report.run_id));
    std::fs::write(&json, report::to_json(report)?).map_err(io)?;
    std::fs::write(
        folder.join(format!("{}.txt", report.run_id)),
        report::to_text(report),
    )
    .map_err(io)?;
    Ok(json)
}
