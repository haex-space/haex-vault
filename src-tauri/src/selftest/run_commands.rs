//! The commands that run the self-test and read its results (spec 111 `contracts/commands.md`).
//! They are guardrails: no agent calls them, so no catalog action exists for any of them, and
//! nothing outside the app can start a run (FR-010). The work is in [`super::run_ops`].

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use ts_rs::TS;
use uuid::Uuid;

use super::cleanup::scratch_of;
use super::declaration;
use super::extension_discovery::find;
use super::extension_files;
use super::guard::RUN;
use super::host::{HostEvent, VaultHost};
use super::report::{result_of, Environment, ReportResult};
use super::run_log::DiagnosticLevel;
use super::run_ops::{
    begin_run, delete_run, extension_plans, extension_suite_infos, read_report, save_report,
    select_all, suite_infos, Chosen, SuiteInfo,
};
use super::runner::RunHost;
use super::store::{self, RunSummary};
use super::suites::{self, platform::AllFilesAccess, Env};
use super::window_checks::{
    Ask, WindowLink, WindowMedia, WindowRequest, WindowStep, ANSWER_WAIT, FIXTURES, INBOX,
};
use super::{EVENT_PROGRESS, EVENT_STATE, EVENT_WINDOW_CHECKS};
use crate::error::{HaexError, Result};
use crate::extensions::agent_tools::frame_request::WindowLinks;
use crate::extensions::agent_tools::tool::Links;
use crate::files::media::MediaServer;
use crate::files::streaming::BytesSource;
use crate::local_data::clear::ClearEnv;
use crate::local_data::folders::{LocalFolder, Roots};
use crate::local_data::report::LocalDataReport;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;
use crate::vault_gate::VaultDb;

/// The answer of `selftest_start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct StartedRun {
    pub run_id: String,
}

/// The answer of `selftest_report_save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SavedReport {
    pub path: String,
}

/// `selftest://progress`: one result as it arrives.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct ProgressEvent {
    pub run_id: String,
    #[ts(type = "import(\"./ReportResult.js\").ReportResult")]
    pub result: ReportResult,
}

/// `selftest://state`: a run started, ended or was stopped.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct StateEvent {
    pub run_id: String,
    pub state: String,
}

fn emit_to_page(app: &AppHandle, event: HostEvent) {
    let sent = match event {
        HostEvent::Progress { run_id, row } => app.emit(
            EVENT_PROGRESS,
            ProgressEvent {
                run_id,
                result: result_of(&row),
            },
        ),
        HostEvent::State { run_id, state } => app.emit(EVENT_STATE, StateEvent { run_id, state }),
    };
    if let Err(error) = sent {
        log::warn!(target: super::run_log::TARGET, "the page could not be told: {error}");
    }
}

#[cfg(target_os = "android")]
fn all_files_access(app: &AppHandle) -> Option<AllFilesAccess> {
    use tauri_plugin_haex_android::HaexAndroidExt;
    let app = app.clone();
    Some(Arc::new(move || app.haex_android().all_files_access()))
}

#[cfg(not(target_os = "android"))]
fn all_files_access(_: &AppHandle) -> Option<AllFilesAccess> {
    None
}

/// The model of this device, never the name the person gave it.
#[cfg(target_os = "android")]
fn device_model(app: &AppHandle) -> Option<String> {
    use tauri_plugin_haex_android::HaexAndroidExt;
    app.haex_android().device_model()
}

#[cfg(not(target_os = "android"))]
fn device_model(_: &AppHandle) -> Option<String> {
    sysinfo::Product::name()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// Serves the files the window plays and returns where.
fn serve_media(media: &MediaServer, tab: &str) -> WindowMedia {
    let url = |name: &str| {
        FIXTURES
            .iter()
            .find(|(fixture, _, _)| *fixture == name)
            .map(|(_, bytes, content_type)| {
                media.register(
                    tab,
                    Arc::new(BytesSource::new(Arc::from(*bytes), *content_type)),
                )
            })
            .unwrap_or_default()
    };
    WindowMedia {
        video: url("video"),
        audio: url("audio"),
        pdf: url("pdf"),
    }
}

fn io_error(error: impl std::fmt::Display) -> HaexError {
    HaexError::Io {
        reason: error.to_string(),
    }
}

/// The environment of this device, for a run and for a report of a run that stored none.
async fn current_environment(
    app: &AppHandle,
    db: &VaultDb,
    scratch_root: &std::path::Path,
) -> Result<Environment> {
    let reference = db
        .read(|q| declaration::read_state(q))
        .await?
        .reference_device;
    let root = scratch_root.to_path_buf();
    let app = app.clone();
    let (model, free) = tokio::task::spawn_blocking(move || {
        let existing = root
            .ancestors()
            .find(|path| path.is_dir())
            .unwrap_or(root.as_path());
        let free = crate::models::download_check::free_bytes(existing).unwrap_or(0);
        (device_model(&app), free)
    })
    .await
    .map_err(io_error)?;
    Ok(Environment::current(model, free, reference))
}

async fn roots(app: &AppHandle, state: &AppState) -> Result<Roots> {
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    Roots::from_app(app, Some(&vault))
}

/// The suites and their checks, then the suites of the installed test extensions.
#[tauri::command]
pub async fn selftest_suites(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<SuiteInfo>> {
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    let found = db
        .read(move |q| find(q, device).map_err(Into::into))
        .await?;
    // Only listed, never run: the window link here is never asked.
    let window = WindowLink::new(
        "listing",
        WindowMedia {
            video: String::new(),
            audio: String::new(),
            pdf: String::new(),
        },
        Arc::new(|_| {}),
        INBOX.clone(),
        ANSWER_WAIT,
    );
    let env = Env {
        window: Some(Arc::new(window)),
        ..Env::default()
    };
    let mut listed = suite_infos(&suites::all(&env));
    listed.extend(extension_suite_infos(&found));
    Ok(listed)
}

/// Starts a run of the chosen suites. A refusal (not eligible, developer mode off, a run is
/// active) comes back at once with its reason and writes nothing; the results arrive as events.
#[tauri::command]
pub async fn selftest_start(
    app: AppHandle,
    state: State<'_, AppState>,
    media: State<'_, MediaServer>,
    suites: Vec<String>,
) -> Result<StartedRun> {
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    let run_id = Uuid::new_v4().to_string();
    let scratch_root = LocalFolder::SelfTestScratch.in_cache(&app)?;
    let vault = state.active_name()?.ok_or(HaexError::NoActiveInstance)?;
    let scratch = scratch_of(&scratch_root, &vault).join(&run_id);
    let reference = db
        .read(|q| declaration::read_state(q))
        .await?
        .reference_device;
    let published = state.is_published_test_vault();
    let classified = state.published_test_vault_classified();

    let found = db
        .read(move |q| find(q, device).map_err(Into::into))
        .await?;

    // Validate the request before registering media grants in the shared media server.
    select_all(suites::all(&Env::default()), &found, &suites)?;

    let media = media.inner().clone();
    let files = serve_media(&media, &run_id);
    let ask: Ask = {
        let app = app.clone();
        Arc::new(move |request: WindowRequest| {
            if let Err(error) = app.emit(EVENT_WINDOW_CHECKS, request) {
                log::warn!(target: super::run_log::TARGET, "the window could not be asked: {error}");
            }
        })
    };
    let window = WindowLink::new(run_id.clone(), files, ask, INBOX.clone(), ANSWER_WAIT);
    let env = Env {
        all_files_access: all_files_access(&app),
        scratch: scratch.clone(),
        window: Some(Arc::new(window)),
        ..Env::default()
    };
    let environment = current_environment(&app, &db, &scratch_root).await?;
    let host: Arc<dyn RunHost> = Arc::new(VaultHost::new(
        db.clone(),
        device,
        published,
        classified,
        {
            let app = app.clone();
            Arc::new(move |event| emit_to_page(&app, event))
        },
        Arc::new(DiagnosticLevel::new(
            db.clone(),
            state.gate().clone(),
            crate::diagnostic_log::emitter(&app),
        )),
        environment,
    ));

    let chosen = select_all(suites::all(&env), &found, &suites)?;
    // The test files of the extensions' suites, outside haex-vault's own places (research A5).
    let test_files = extension_files::folder(&std::env::temp_dir(), &run_id);
    let files = if chosen.extensions.is_empty() {
        BTreeMap::new()
    } else {
        // Without them the extensions' suites say so and the app's suites still run (FR-011).
        extension_files::write(&test_files).unwrap_or_else(|error| {
            log::warn!(target: super::run_log::TARGET, "no test files: {error}");
            BTreeMap::new()
        })
    };
    let remove_test_files = {
        let test_files = test_files.clone();
        move || {
            if let Err(error) = extension_files::remove(&test_files) {
                log::warn!(target: super::run_log::TARGET, "the test files stayed: {error}");
            }
        }
    };

    let ended = media.clone();
    let media_tab = run_id.clone();
    let cleanup = move || {
        ended.release_tab(&media_tab);
        if let Err(error) = std::fs::remove_dir_all(&scratch) {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!(target: super::run_log::TARGET, "the scratch folder stayed: {error}");
            }
        }
        remove_test_files();
    };
    let links: Arc<dyn Links> = Arc::new(WindowLinks {
        app: app.clone(),
        drawn: true,
    });
    let extensions = extension_plans(&db, &links, &files, chosen.extensions);
    let kind = if published { "published" } else { "custom" };
    if let Err(refused) = begin_run(
        host,
        &RUN,
        &run_id,
        kind,
        reference,
        Chosen {
            suites: chosen.suites,
            extensions,
        },
        cleanup,
    )
    .await
    {
        media.release_tab(&run_id);
        if let Err(error) = extension_files::remove(&test_files) {
            log::warn!(target: super::run_log::TARGET, "the test files stayed: {error}");
        }
        return Err(refused);
    }
    Ok(StartedRun { run_id })
}

/// Ends the run at the next check; the state becomes `stopped`. With no run it does nothing.
#[tauri::command]
pub async fn selftest_stop(state: State<'_, AppState>) -> Result<()> {
    active_database(&state)?;
    RUN.request_stop();
    Ok(())
}

/// The window reports the steps of its own checks (R6).
#[tauri::command]
pub async fn selftest_window_steps(
    state: State<'_, AppState>,
    run_id: String,
    steps: Vec<WindowStep>,
) -> Result<()> {
    active_database(&state)?;
    INBOX.deliver(&run_id, steps)
}

/// The runs, newest first, with the space each takes.
#[tauri::command]
pub async fn selftest_runs(state: State<'_, AppState>) -> Result<Vec<RunSummary>> {
    let db = active_database(&state)?;
    db.read(|q| store::list_runs(q)).await
}

async fn report_of(
    app: &AppHandle,
    state: &AppState,
    db: &VaultDb,
    run_id: &str,
) -> Result<super::report::Report> {
    let roots = roots(app, state).await?;
    let logs = LocalFolder::VaultLogs
        .path(&roots)
        .ok_or(HaexError::NoActiveInstance)?;
    let scratch_root = LocalFolder::SelfTestScratch.in_cache(app)?;
    let current = current_environment(app, db, &scratch_root).await?;
    read_report(db, &logs, run_id, &current).await
}

/// The structured report of a finished run.
#[tauri::command]
pub async fn selftest_run(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<super::report::Report> {
    let db = active_database(&state)?;
    report_of(&app, &state, &db, &run_id).await
}

/// Writes the report of a run as `.json` and `.txt` into the vault's `selftest` folder.
#[tauri::command]
pub async fn selftest_report_save(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<SavedReport> {
    let _saving = RUN
        .begin_work("report-save")
        .map_err(|_| HaexError::LocalDataBusy {
            kind_id: super::KIND.to_owned(),
            reason: "a self-test run or delete is active".to_owned(),
        })?;
    let db = active_database(&state)?;
    let report = report_of(&app, &state, &db, &run_id).await?;
    let roots = roots(&app, &state).await?;
    let folder = LocalFolder::SelfTestReports
        .path(&roots)
        .ok_or(HaexError::NoActiveInstance)?;
    let path = tokio::task::spawn_blocking(move || save_report(&folder, &report))
        .await
        .map_err(io_error)??;
    let (id, stored) = (run_id, path.to_string_lossy().into_owned());
    let noted = stored.clone();
    db.write(move |tx| store::set_report_file(tx, &id, &noted))
        .await?;
    Ok(SavedReport { path: stored })
}

/// Deletes one run with its results for good, after the page's confirmation, and compacts the file.
#[tauri::command]
pub async fn selftest_delete_run(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
) -> Result<LocalDataReport> {
    let db = active_database(&state)?;
    let roots = roots(&app, &state).await?;
    let report_folder = LocalFolder::SelfTestReports
        .path(&roots)
        .ok_or(HaexError::NoActiveInstance)?;
    let report_folder_for_delete = report_folder.clone();
    let report = tokio::task::spawn_blocking(move || {
        delete_run(
            &ClearEnv::standard(&db, &roots),
            &RUN,
            &run_id,
            Some(&report_folder_for_delete),
        )
    })
    .await
    .map_err(io_error)??;
    if let Err(error) = app.emit(crate::local_data::commands::CHANGED_EVENT, &report) {
        log::warn!("self-test: could not announce the deletion: {error}");
    }
    Ok(report)
}
