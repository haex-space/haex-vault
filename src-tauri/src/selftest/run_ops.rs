//! What the commands of the developer page do, apart from the Tauri glue (spec 111
//! `contracts/commands.md`): list the suites, admit and start a run, read and save a report, delete
//! a run. Kept free of the app handle so each can be tested on its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use super::extension_backend::VaultExtensionBackend;
use super::extension_buffers;
use super::extension_discovery::TestExtension;
use super::extension_suite::ExtensionRef;
use super::guard::RunGuard;
use super::report::{self, Environment, Report};
use super::runner::{self, RunHost, RunPlan};
use super::runner_extensions::ExtensionPlan;
use super::store;
use super::suite::Suite;
use super::KIND;
use crate::error::{HaexError, Result};
use crate::extensions::agent_tools::tool::Links;
use crate::extensions::registry::list::effective_manifest;
use crate::local_data::clear::{authorize, clear_rows, ClearEnv};
use crate::local_data::report::LocalDataReport;
use crate::storage::query::Query;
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
    /// The name an extension gives its suite; the app's suites are named by the page.
    pub name: Option<String>,
    /// The title of the extension that delivers the suite; `null` for the app's.
    pub extension: Option<String>,
    /// The app's checks; an extension's checks are its own and arrive with its results.
    #[ts(type = "Array<import(\"./CheckInfo.js\").CheckInfo>")]
    pub checks: Vec<CheckInfo>,
}

/// The suites and their checks, for the page to offer.
pub fn suite_infos(suites: &[Suite]) -> Vec<SuiteInfo> {
    suites
        .iter()
        .map(|suite| SuiteInfo {
            id: suite.id.to_owned(),
            name: None,
            extension: None,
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

/// The suites of the installed test extensions, as `<extension id>/<suite id>`, after the app's.
pub fn extension_suite_infos(found: &[TestExtension]) -> Vec<SuiteInfo> {
    found
        .iter()
        .flat_map(|ext| {
            ext.suites.iter().map(|suite| SuiteInfo {
                id: ext_suite_id(ext.id, &suite.id),
                name: Some(suite.name.clone()),
                extension: Some(ext.title.clone()),
                checks: Vec::new(),
            })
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

/// The id a choice uses for a suite of an extension: the extension and the suite, joined by `/`. The
/// app's own suite ids hold no `/`, so the two never meet.
pub fn ext_suite_id(extension: Uuid, suite: &str) -> String {
    format!("{extension}/{suite}")
}

/// The suites of one extension the person chose.
pub struct ExtensionChoice {
    pub extension: TestExtension,
    /// Their ids, in the order of the extension's manifest.
    pub suites: Vec<String>,
}

/// What a start chose: app suites, and suites of extensions.
pub struct Selection {
    pub suites: Vec<Suite>,
    pub extensions: Vec<ExtensionChoice>,
}

/// [`select`] for a choice that may include suites of the extensions in `found`. An unknown suite or
/// extension, or an empty choice, is refused. Extensions keep their order, and each one's suites
/// the order of its manifest.
pub fn select_all(
    suites: Vec<Suite>,
    found: &[TestExtension],
    ids: &[String],
) -> Result<Selection> {
    if ids.is_empty() {
        return Err(invalid("choose at least one suite".to_owned()));
    }
    let (of_extensions, of_app): (Vec<String>, Vec<String>) =
        ids.iter().cloned().partition(|id| id.contains('/'));
    let suites = if of_app.is_empty() {
        Vec::new()
    } else {
        select(suites, &of_app)?
    };
    let known = |id: &String| {
        found.iter().any(|ext| {
            ext.suites
                .iter()
                .any(|suite| ext_suite_id(ext.id, &suite.id) == *id)
        })
    };
    if let Some(unknown) = of_extensions.iter().find(|id| !known(id)) {
        return Err(invalid(format!("there is no suite {unknown}")));
    }
    let extensions = found
        .iter()
        .filter_map(|ext| {
            let chosen: Vec<String> = ext
                .suites
                .iter()
                .filter(|suite| of_extensions.contains(&ext_suite_id(ext.id, &suite.id)))
                .map(|suite| suite.id.clone())
                .collect();
            (!chosen.is_empty()).then(|| ExtensionChoice {
                extension: ext.clone(),
                suites: chosen,
            })
        })
        .collect();
    Ok(Selection { suites, extensions })
}

/// What a run is given to run: the suites of the app and the extensions with their suites.
pub struct Chosen {
    pub suites: Vec<Suite>,
    pub extensions: Vec<ExtensionPlan>,
}

/// How long one suite of an extension may take once its frame is open: the suite runs and its results
/// are written. Opening the frame has limits of its own (`frame_request.rs`).
pub const EXTENSION_SUITE_DEADLINE: Duration = Duration::from_secs(120);

/// What the runner needs for the extensions that were chosen: the call goes through `links` and
/// names the test `files` of the run, the results are read from `db`.
pub fn extension_plans(
    db: &VaultDb,
    links: &Arc<dyn Links>,
    files: &BTreeMap<String, String>,
    choices: Vec<ExtensionChoice>,
) -> Vec<ExtensionPlan> {
    choices
        .into_iter()
        .map(|choice| ExtensionPlan {
            extension: ExtensionRef {
                id: choice.extension.id.to_string(),
                name: choice.extension.title.clone(),
            },
            suites: choice.suites,
            backend: Arc::new(
                VaultExtensionBackend::new(db.clone(), Arc::clone(links), choice.extension)
                    .with_files(files.clone()),
            ),
            deadline: EXTENSION_SUITE_DEADLINE,
        })
        .collect()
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
    chosen: Chosen,
    after: impl FnOnce() + Send + 'static,
) -> Result<()> {
    let running = runner::admit(&*host, guard, run_id).await?;
    let (run_id, vault_kind) = (run_id.to_owned(), vault_kind.to_owned());
    tokio::spawn(async move {
        let plan = RunPlan {
            run_id: run_id.clone(),
            vault_kind,
            suites: &chosen.suites,
            reference_device,
            extensions: &chosen.extensions,
        };
        if let Err(error) = runner::run(&*host, running, plan).await {
            log::warn!(target: super::run_log::TARGET, "{} failed: {error}", super::run_log::tag(&run_id));
        }
        let _ = tokio::task::spawn_blocking(after).await;
    });
    Ok(())
}

/// Deletes one run with its results, for good: the rows go, with what the run left in the tables of
/// extensions, then the vault file is compacted so no
/// trace stays in its free pages (SC-014). Refused while a run is active. The diagnostic log is not
/// touched (FR-024).
pub fn delete_run(
    env: &ClearEnv<'_>,
    guard: &RunGuard,
    run_id: &str,
    reports: Option<&Path>,
) -> Result<LocalDataReport> {
    let _deleting = guard
        .begin_work("delete-run")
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
    // The buffers first: if they cannot be deleted, the run stays listed and can be deleted again.
    let report = clear_rows(env, &target, &|conn| {
        extension_buffers::delete_buffered(conn, Some(run_id))?;
        store::delete_run_rows(conn, run_id)
    })?;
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
    let (run, results, titles) = db
        .read(move |q| {
            let run = store::read_run(q, &id)?;
            let results = store::read_results(q, &id)?;
            let titles = titles_of(q, &results)?;
            Ok((run, results, titles))
        })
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
    let mut report = report::build(&run, &results, current, lines)?;
    for result in &mut report.results {
        result.source_name = titles.get(&result.source).cloned();
    }
    Ok(report)
}

/// The titles of the extensions that delivered `results`, by id. One that is no longer installed
/// has none: the report then names it by its id only.
fn titles_of(
    q: &mut impl Query,
    results: &[store::ResultRow],
) -> haex_crdt::Result<BTreeMap<String, String>> {
    let sources: BTreeSet<&str> = results.iter().map(|row| row.source.as_str()).collect();
    let mut titles = BTreeMap::new();
    for source in sources {
        let Ok(id) = Uuid::parse_str(source) else {
            continue;
        };
        if let Some((_, manifest)) = effective_manifest(q, id)? {
            titles.insert(source.to_owned(), manifest.title().to_owned());
        }
    }
    Ok(titles)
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
