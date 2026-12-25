//! The commands of the developer page for the gate and the declaration (spec 111
//! `contracts/commands.md`). They are guardrails: no agent calls them, so no catalog action exists.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use super::declaration;
use super::eligibility::{self, Eligibility, Refusal};
use super::extension_discovery::{find, TestExtension};
use super::guard::RUN;
use super::run_ops::ext_suite_id;
use crate::diagnostic_log::now_ms;
use crate::error::{HaexError, Result};
use crate::extensions::dev;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;
use crate::vault_gate::VaultDb;

/// Why the self-test may not run here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SelfTestRefusal {
    DeveloperModeOff,
    ClassificationPending,
    NotATestVault,
}

/// What the gate says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SelfTestEligibility {
    Published,
    Declared,
    Refused {
        #[ts(type = "import(\"./SelfTestRefusal.js\").SelfTestRefusal")]
        reason: SelfTestRefusal,
    },
}

/// What the developer page shows about the self-test of this vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct SelfTestStatus {
    pub developer_mode: bool,
    #[ts(type = "import(\"./SelfTestEligibility.js\").SelfTestEligibility")]
    pub eligibility: SelfTestEligibility,
    #[ts(type = "number | null")]
    pub declared_at_ms: Option<i64>,
    pub reference_device: bool,
    /// The published test vault: it is declared by what it is, so the page offers neither the
    /// declaration nor ending it, nor the reference switch.
    pub published: bool,
    /// The run in progress, `null` when none.
    pub active_run: Option<String>,
    /// The installed extensions that deliver suites (contracts/test-extension.md), `null` when
    /// they could not be read.
    #[ts(type = "Array<import(\"./TestExtensionInfo.js\").TestExtensionInfo> | null")]
    pub test_extensions: Option<Vec<TestExtensionInfo>>,
}

/// An installed extension that delivers suites, as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct TestExtensionInfo {
    pub id: String,
    pub title: String,
    #[ts(type = "Array<import(\"./TestSuiteInfo.js\").TestSuiteInfo>")]
    pub suites: Vec<TestSuiteInfo>,
}

/// A suite of an extension; `id` is what `selftest_start` takes for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct TestSuiteInfo {
    pub id: String,
    pub name: String,
}

impl From<Eligibility> for SelfTestEligibility {
    fn from(value: Eligibility) -> Self {
        match value {
            Eligibility::Published => Self::Published,
            Eligibility::Declared => Self::Declared,
            Eligibility::Refused(Refusal::DeveloperModeOff) => Self::Refused {
                reason: SelfTestRefusal::DeveloperModeOff,
            },
            Eligibility::Refused(Refusal::ClassificationPending) => Self::Refused {
                reason: SelfTestRefusal::ClassificationPending,
            },
            Eligibility::Refused(Refusal::NotATestVault) => Self::Refused {
                reason: SelfTestRefusal::NotATestVault,
            },
        }
    }
}

fn info_of(ext: TestExtension) -> TestExtensionInfo {
    TestExtensionInfo {
        id: ext.id.to_string(),
        title: ext.title,
        suites: ext
            .suites
            .into_iter()
            .map(|suite| TestSuiteInfo {
                id: ext_suite_id(ext.id, &suite.id),
                name: suite.name,
            })
            .collect(),
    }
}

/// The status of this vault for `device`.
pub async fn status_of(
    db: &VaultDb,
    device: Uuid,
    active_run: Option<String>,
    published_for_session: bool,
    classification_complete: bool,
) -> Result<SelfTestStatus> {
    db.read(move |q| {
        let developer_mode = dev::mode(q, device)?;
        let eligibility = eligibility::check_session(
            q,
            developer_mode,
            published_for_session,
            classification_complete,
        )?;
        let state = declaration::read_state(q)?;
        // Unknown is not empty, and it must neither hide the vault's state (the test-vault banner)
        // nor turn a write that committed into an error.
        let test_extensions = match find(q, device) {
            Ok(found) => Some(found.into_iter().map(info_of).collect()),
            Err(error) => {
                log::warn!(target: super::run_log::TARGET, "the test extensions are unknown: {error}");
                None
            }
        };
        Ok(SelfTestStatus {
            developer_mode,
            eligibility: eligibility.into(),
            declared_at_ms: state.declared_at_ms,
            reference_device: state.reference_device,
            published: published_for_session,
            active_run,
            test_extensions,
        })
    })
    .await
}

/// Declares the vault a test vault.
pub async fn declare_in(
    db: &VaultDb,
    device: Uuid,
    now_ms: i64,
    published_for_session: bool,
) -> Result<()> {
    db.write(move |tx| {
        ensure_developer_mode(tx, device)?;
        declaration::declare(tx, published_for_session, now_ms)
    })
    .await
}

/// Ends the declaration.
pub async fn undeclare_in(db: &VaultDb, device: Uuid, published_for_session: bool) -> Result<()> {
    db.write(move |tx| {
        ensure_developer_mode(tx, device)?;
        declaration::undeclare(tx, published_for_session)
    })
    .await
}

fn ensure_developer_mode(tx: &mut impl crate::storage::query::Query, device: Uuid) -> Result<()> {
    if !dev::mode(tx, device)? {
        return Err(HaexError::InvalidInput {
            reason: "developer mode is off".into(),
        });
    }
    Ok(())
}

async fn status(app: &AppHandle, db: &VaultDb) -> Result<SelfTestStatus> {
    let device = current_device_uuid(app, db)?;
    let state = app.state::<AppState>();
    status_of(
        db,
        device,
        RUN.active_run(),
        state.is_published_test_vault(),
        state.published_test_vault_classified(),
    )
    .await
}

/// Developer mode, the gate, the reference mark and the active run.
#[tauri::command]
pub async fn selftest_status(app: AppHandle, state: State<'_, AppState>) -> Result<SelfTestStatus> {
    let db = active_database(&state)?;
    status(&app, &db).await
}

/// Declares this vault a test vault, after the page's confirmation.
#[tauri::command]
pub async fn selftest_declare(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SelfTestStatus> {
    state.ensure_not_published_test_vault()?;
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    declare_in(&db, device, now_ms(), state.is_published_test_vault()).await?;
    let status = status(&app, &db).await?;
    emit_status_changed(&app, &status);
    Ok(status)
}

fn emit_status_changed(app: &AppHandle, status: &SelfTestStatus) {
    if let Err(error) = app.emit("selftest-status-changed", status) {
        log::warn!("selftest: could not refresh test-vault banners: {error}");
    }
}

/// Ends the declaration of this vault, after the page's confirmation.
#[tauri::command]
pub async fn selftest_undeclare(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SelfTestStatus> {
    state.ensure_not_published_test_vault()?;
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    undeclare_in(&db, device, state.is_published_test_vault()).await?;
    let status = status(&app, &db).await?;
    emit_status_changed(&app, &status);
    Ok(status)
}

/// Marks or unmarks this device as a reference device.
#[tauri::command]
pub async fn selftest_set_reference(
    app: AppHandle,
    state: State<'_, AppState>,
    on: bool,
) -> Result<SelfTestStatus> {
    state.ensure_not_published_test_vault()?;
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    db.write(move |tx| {
        ensure_developer_mode(tx, device)?;
        declaration::set_reference(tx, on)
    })
    .await?;
    status(&app, &db).await
}
