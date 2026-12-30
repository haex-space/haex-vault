//! Provider commands: add / list / get / delete + refresh model listing.
//!
//! CRUD is provider-kind-agnostic; the refresh path dispatches on
//! the persisted adapter discriminator to build the right adapter.
//! `cli_delegate` live invocation is spec 007-cli-delegate.
//! Adding a provider (its checks and first refresh) lives in `add.rs`.

pub mod abacus_signin;
pub mod abacus_stand_in;
pub(crate) mod account_names;
mod add;

mod adapters;

#[cfg(test)]
use adapters::legacy_adapter_for_url;
pub(crate) use adapters::{build_adapter, build_adapter_with_tools, repair_legacy_adapter};

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod add_tests;
pub mod capabilities;
pub mod connect;
pub(crate) mod connect_abacus;
#[cfg(test)]
mod connect_tests;
pub mod delegate_credential;
pub(crate) mod delete_cleanup;
#[cfg(test)]
mod delete_cleanup_tests;
pub mod local;
#[cfg(test)]
mod older_version_tests;
#[cfg(test)]
mod openai_compatible_tests;
pub(crate) mod provider_models;
#[cfg(test)]
mod provider_models_tests;
pub(crate) mod provider_settings;
#[cfg(test)]
mod provider_settings_tests;
#[cfg(test)]
mod providers_tests;
pub mod refresh_all;
#[cfg(test)]
mod refresh_all_tests;
pub(crate) mod set_connection;
#[cfg(test)]
mod set_connection_tests;
pub(crate) mod sign_out;
#[cfg(test)]
mod sign_out_tests;
pub mod unverified;
#[cfg(test)]
#[path = "unverified_tests.rs"]
mod unverified_tests;
pub(crate) mod vendor_lock;

use serde::Serialize;
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::adapters::cli_delegate::same_codex_account;
use crate::adapters::{AdapterError, ProviderModel};
use crate::cli_tools::runtime::DelegateTools;
use crate::error::{HaexError, Result};
use crate::model_capabilities::ModelCapabilities;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models::{self as models_store, IntegrityStatus, ModelRow, SourceKind};
use crate::storage::providers::{self as storage, Provider, ProviderKind};
use crate::vault_gate::{ChildRegistry, VaultDb};

pub use add::{AddProviderArgs, AddProviderResult};
#[cfg(test)]
use test_support::do_refresh;

/// Adds a provider through [`add::add`]: the checks per kind, the row and the
/// first refresh of its models.
#[tauri::command]
pub async fn add_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    args: AddProviderArgs,
) -> Result<AddProviderResult> {
    let db = active_database(&state)?;
    let tools = crate::cli_tools::tools_of_open_vault(&app, &state).ok();
    add::add_with(&db, args, now_ms(), tools, state.gate().children()).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPayload {
    pub id: Uuid,
    pub kind: ProviderKind,
    pub adapter: Option<String>,
    pub name: String,
    pub base_url: Option<String>,
    /// True when a credentials blob is present; the blob itself is
    /// never returned to the frontend.
    pub has_credentials: bool,
    pub created_at: i64,
    /// False while the person has switched the provider off (spec 121 FR-013).
    pub enabled: bool,
    /// The name the person chose, as typed (spec 121 FR-014); `name` already is the one to show.
    pub display_name: Option<String>,
    /// The name the provider was given, shown as the default of an empty display name.
    pub default_name: String,
}

impl From<Provider> for ProviderPayload {
    fn from(p: Provider) -> Self {
        ProviderPayload {
            name: p.shown_name().to_owned(),
            default_name: p.name.clone(),
            id: p.id,
            kind: p.kind,
            adapter: p.adapter,
            base_url: p.base_url,
            has_credentials: p.credentials.is_some(),
            created_at: p.created_at,
            enabled: p.enabled,
            display_name: p.display_name,
        }
    }
}

/// Lists all providers configured on this instance.
#[tauri::command]
pub async fn list_providers(state: State<'_, AppState>) -> Result<Vec<ProviderPayload>> {
    let db = active_database(&state)?;
    let mut rows = db.read(move |r| storage::list_providers(r)).await?;
    account_names::resolve(&mut rows);
    Ok(rows.into_iter().map(Into::into).collect())
}

/// Payload returned by [`refresh_provider_models`]. Reports what the
/// live fetch produced; the frontend can then re-query `models` via
/// the existing storage path for full display data.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshProviderModelsResult {
    pub provider_id: Uuid,
    pub model_count: usize,
    pub fetched_at: i64,
}

/// Fetches the given provider's model catalog live and replaces the
/// cached `models` rows for it. Plan §"Anbietermodelle": "Modelllisten
/// werden immer abgefragt, nie hartkodiert." A failed fetch leaves the
/// existing cache untouched — the caller sees an error and the UI
/// stays on the previous listing (or empty state).
///
/// Never routes for `ProviderKind::Local` — local models are managed
/// via the download/import commands. `ProviderKind::CliDelegate`
/// awaits a separate design pass and returns `InvalidInput`.
#[tauri::command]
pub async fn refresh_provider_models(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: Uuid,
) -> Result<RefreshProviderModelsResult> {
    let db = active_database(&state)?;
    let provider = db
        .read(move |r| storage::get_provider(r, provider_id))
        .await?
        .ok_or_else(|| HaexError::InvalidInput {
            reason: format!("provider {provider_id} not found"),
        })?;

    if !provider.enabled {
        return Err(HaexError::InvalidInput {
            reason: "provider is switched off".to_owned(),
        });
    }

    let tools = crate::cli_tools::tools_of_open_vault(&app, &state).ok();
    let children = state.gate().children();
    let model_count = state
        .gate()
        .run(do_refresh_with(&db, &provider, tools, children))
        .await??;

    Ok(RefreshProviderModelsResult {
        provider_id,
        model_count,
        fetched_at: now_ms(),
    })
}

/// Frontend view of a provider-scoped model row. Local providers
/// intentionally return an empty list from this command — installed
/// GGUFs come through `list_installed_models` and carry file-system
/// info the api_key rows do not.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelPayload {
    pub id: String,
    pub name: String,
    pub provider_id: Uuid,
    pub context_window: Option<i64>,
    /// What this model supports (spec 012); `None` means not determined.
    pub capabilities: Option<ModelCapabilities>,
    /// The person hid it from every offer (spec 121 FR-020); it stays in this list.
    pub hidden: bool,
    /// The person added it by its identifier; a refresh keeps it (spec 121 FR-023).
    pub user_added: bool,
}

impl ProviderModelPayload {
    pub(crate) fn of(row: ModelRow, hidden: bool) -> Self {
        Self {
            user_added: row.source_kind == SourceKind::UserAdded,
            id: row.id,
            name: row.name,
            provider_id: row.provider_id,
            context_window: row.context_window,
            capabilities: row.capabilities,
            hidden,
        }
    }
}

/// Reads the cached models for one provider. Does NOT trigger a live
/// fetch — call `refresh_provider_models` for that.
#[tauri::command]
pub async fn list_provider_models(
    state: State<'_, AppState>,
    provider_id: Uuid,
) -> Result<Vec<ProviderModelPayload>> {
    let db = active_database(&state)?;
    let (rows, hidden) = db
        .read(move |r| {
            Ok((
                models_store::list_models_by_provider(r, provider_id)?,
                crate::storage::hidden_models::hidden_of(r, provider_id)?,
            ))
        })
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let hidden = hidden.contains(&r.id);
            ProviderModelPayload::of(r, hidden)
        })
        .collect())
}

/// [`do_refresh`] with the tools of the open vault: a Codex account's models are asked of the
/// installed program, which a refresh without them cannot start.
async fn do_refresh_with(
    db: &VaultDb,
    provider: &Provider,
    tools: Option<DelegateTools>,
    children: ChildRegistry,
) -> Result<usize> {
    // The caller's `provider` may be older than the switch: a refresh that waited its turn (the
    // sequence at vault open) asks the stored row again before it contacts anyone (spec 121 FR-013).
    let id = provider.id;
    if db
        .read(move |r| Ok(storage::get_provider(r, id)?.is_some_and(|p| !p.is_usable())))
        .await?
    {
        return Err(HaexError::InvalidInput {
            reason: "provider is switched off or signed out".to_owned(),
        });
    }
    let provider = repair_legacy_adapter(db, provider).await?;
    let adapter =
        build_adapter_with_tools(&provider, None, tools, Some(db.clone()), Some(children))?;
    let fetched = adapter.list_models().await.map_err(map_adapter_error)?;

    let fetched_at = now_ms();
    let provider_id = provider.id;
    let credentials = provider.credentials.clone();
    let base_url = provider.base_url.clone();
    let rows: Vec<ModelRow> = fetched
        .into_iter()
        .map(|m| compose_model_row(provider_id, fetched_at, m))
        .collect();
    let model_count = rows.len();

    let credentials_match = db
        .write(move |tx| {
            let Some(current) = storage::get_provider(tx, provider_id)? else {
                return Ok(false);
            };
            // A read that started at the old address or with the old key must not replace the
            // models the new connection has read (spec 121 FR-017).
            // Codex may have refreshed its token while it listed the models; that is still the
            // same account.
            let same_key = current.credentials == credentials
                || matches!(
                    (&current.credentials, &credentials),
                    (Some(now), Some(then)) if current.kind == ProviderKind::CliDelegate
                        && current.adapter.as_deref() == Some("codex")
                        && same_codex_account(then, now)
                );
            if !same_key || current.base_url != base_url {
                return Ok(false);
            }
            models_store::replace_provider_models(tx, provider_id, &rows)?;
            Ok(true)
        })
        .await?;
    if !credentials_match {
        return Err(HaexError::InvalidInput {
            reason: "provider connection changed during model refresh; try again".into(),
        });
    }

    Ok(model_count)
}

/// Adapter id of the generic OpenAI-compatible provider (spec 055 R7).
pub(crate) const OPENAI_COMPATIBLE: &str = "openai_compatible";

/// Whether a provider of this adapter may be saved without a key.
fn key_is_optional(adapter: Option<&str>) -> bool {
    adapter == Some(OPENAI_COMPATIBLE)
}

/// Validates the adapter discriminator before storing an API-key provider.
/// Dispatch must remain explicit as more vendor adapters are added.
fn validate_adapter(adapter: Option<&str>) -> Result<()> {
    match adapter {
        Some("anthropic") | Some(OPENAI_COMPATIBLE) => Ok(()),
        Some(other) => Err(HaexError::InvalidInput {
            reason: format!("unsupported provider adapter: {other}"),
        }),
        None => Err(HaexError::InvalidInput {
            reason: "api_key provider requires adapter".into(),
        }),
    }
}

pub(crate) fn compose_model_row(provider_id: Uuid, fetched_at: i64, m: ProviderModel) -> ModelRow {
    // Composite id per plan §"Datenmodell". Keeps the same remote id
    // distinguishable when the operator configures two accounts with
    // the same provider.
    ModelRow {
        id: format!("{provider_id}:{}", m.remote_id),
        provider_id,
        name: m.display_name,
        context_window: m.context_window,
        fetched_at: Some(fetched_at),
        // API providers do not need a local tokenizer — the vendor's
        // server-side tokenizer handles that.
        tokenizer_repo: None,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        file_sha256: None,
        integrity_status: IntegrityStatus::Unknown,
        source_kind: SourceKind::Provider,
        // An all-`None` answer is stored as SQL NULL ("not determined").
        capabilities: (!m.capabilities.is_undetermined()).then_some(m.capabilities),
    }
}

pub(crate) fn map_adapter_error(err: AdapterError) -> HaexError {
    // Surface `InvalidCredentials` as its own kind so the frontend can
    // render "Ungültige Zugangsdaten" per plan §"Anbietermodelle".
    // Other adapter errors ride the generic `InvalidInput` bucket for
    // now — a dedicated `HaexError::Provider*` variant lands with the
    // chat integration in slice (b), when the UI needs finer control.
    match err {
        AdapterError::InvalidCredentials => HaexError::InvalidInput {
            reason: "provider rejected credentials".into(),
        },
        AdapterError::Http { reason } => HaexError::InvalidInput {
            reason: format!("provider transport error: {reason}"),
        },
        AdapterError::Status { status, body } => HaexError::InvalidInput {
            reason: format!("provider returned {status}: {body}"),
        },
        AdapterError::Parse { reason } => HaexError::InvalidInput {
            reason: format!("provider response parse error: {reason}"),
        },
        AdapterError::Unavailable { reason } => HaexError::InvalidInput {
            reason: format!("backend unavailable: {reason}"),
        },
        AdapterError::UntrustedCertificate { reason } => HaexError::UntrustedCertificate { reason },
    }
}

fn format_haex_error(err: &HaexError) -> String {
    match err {
        HaexError::InvalidInput { reason } => reason.clone(),
        other => other.to_string(),
    }
}

/// Deletes a provider by id. Callers (frontend) are responsible for
/// warning the operator when a provider still has referencing threads
/// or models — the schema does not enforce foreign keys.
#[tauri::command]
pub async fn delete_provider(
    state: State<'_, AppState>,
    chat: State<'_, crate::chat::session::ChatState>,
    connect_state: State<'_, connect::DelegateConnectState>,
    id: Uuid,
) -> Result<()> {
    let db = active_database(&state)?;
    // An account with a request or a sign-in under way stays until that has ended (spec 128).
    if crate::cli_tools::uses::account_in_use(id) || connect_state.is_connecting(id) {
        return Err(HaexError::InvalidInput {
            reason: crate::cli_tools::install::InstallError::InUse.to_string(),
        });
    }
    let update_lock = chat.provider_connection_update_lock(id);
    let _update = update_lock.lock().await;
    state.gate().run(delete_provider_in(&db, id)).await??;
    chat.clear_provider_session(id);
    Ok(())
}

/// [`delete_provider`] on a vault at hand. A vendor whose credential is an entry of the password
/// manager (spec 096) loses the entries of the removed account with its row, and with its last row
/// every entry of the vendor. An entry that is already gone is fine.
pub(crate) async fn delete_provider_in(db: &VaultDb, id: Uuid) -> Result<()> {
    let provider = db.read(move |r| storage::get_provider(r, id)).await?;
    let Some(provider) = provider else {
        return Ok(());
    };
    let vendor = provider
        .adapter
        .filter(|_| provider.kind == ProviderKind::CliDelegate)
        .filter(|vendor| delegate_credential::lives_in_password_manager(vendor));
    if let Some(vendor) = vendor {
        // Keep the provider row until cleanup succeeds. If deleting credentials fails partway,
        // retrying by provider id will still find the vendor and can finish the cleanup.
        let _lifecycle = vendor_lock::hold(&vendor).await;
        let wanted = vendor.clone();
        let last = db
            .read(move |r| storage::cli_delegate_provider_ids(r, &wanted))
            .await?
            == [id];
        if last {
            delegate_credential::delete(db, &vendor).await?;
        } else {
            let legacy = delegate_credential::may_use_legacy(db, &vendor, id).await?;
            delegate_credential::delete_account(db, &vendor, id, legacy).await?;
        }
    }
    // The models of a provider and everything that names one of them go with it (spec 121
    // FR-019), whatever its kind; a model of a server that is added anew is read again.
    db.write(move |tx| {
        account_names::store_resolved_names(tx)?;
        delete_cleanup::remove_provider(tx, id)?;
        storage::delete_provider(tx, id)?;
        Ok(())
    })
    .await?;
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
