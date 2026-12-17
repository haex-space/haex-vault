//! Changing where an OpenAI-compatible endpoint is reached (spec 121 FR-017, FR-018): its address
//! and its access key. The key is write-only: it goes in and never comes back out; the view only
//! learns whether one is stored (`has_credentials`). Either change is followed by a read of the
//! models; a failed read keeps the models read before and says why, so a typing slip in the address
//! costs nothing.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

use super::add::validate_openai_compatible_base_url;
use super::{do_refresh_with, format_haex_error, ProviderPayload, OPENAI_COMPATIBLE};
use crate::cli_tools::runtime::DelegateTools;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::providers::{self as storage, ProviderKind};
use crate::vault_gate::{ChildRegistry, VaultDb};

/// What to change; a field left out stays as it is.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetConnectionArgs {
    pub provider_id: Uuid,
    /// The new address; checked as the add form checks it.
    #[serde(default)]
    pub base_url: Option<String>,
    /// A new access key; an empty one is refused (use `clear_key`).
    #[serde(default)]
    pub api_key: Option<String>,
    /// Remove the stored key: a server in the own network often wants none.
    #[serde(default)]
    pub clear_key: bool,
}

/// The provider as stored now, and how the read that followed went. The row is changed in any case.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetConnectionResult {
    pub provider: ProviderPayload,
    /// `None` when nothing was read (the endpoint is switched off, or the call changed nothing).
    pub model_count: Option<usize>,
    pub refresh_error: Option<String>,
}

/// Changes the address and/or the access key of one endpoint and reads its models again.
#[tauri::command]
pub async fn set_provider_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    args: SetConnectionArgs,
) -> Result<SetConnectionResult> {
    let db = active_database(&state)?;
    let tools = crate::cli_tools::tools_of_open_vault(&app, &state).ok();
    let children = state.gate().children();
    state
        .gate()
        .run(set_connection_with(&db, args, tools, children))
        .await?
}

/// [`set_provider_connection`] on a vault at hand.
pub(crate) async fn set_connection_with(
    db: &VaultDb,
    args: SetConnectionArgs,
    tools: Option<DelegateTools>,
    children: ChildRegistry,
) -> Result<SetConnectionResult> {
    let base_url = match args.base_url.as_deref().map(str::trim) {
        Some(url) => {
            validate_openai_compatible_base_url(url)?;
            Some(url.to_owned())
        }
        None => None,
    };
    if args.clear_key && args.api_key.is_some() {
        return Err(HaexError::InvalidInput {
            reason: "give a new access key or remove it, not both".into(),
        });
    }
    let new_key = match args.api_key.as_deref().map(str::trim) {
        Some("") => {
            return Err(HaexError::InvalidInput {
                reason: "an empty access key is not stored; remove the key instead".into(),
            })
        }
        Some(key) => Some(key.as_bytes().to_vec()),
        None => None,
    };
    if base_url.is_none() && new_key.is_none() && !args.clear_key {
        return Err(HaexError::InvalidInput {
            reason: "nothing to change".into(),
        });
    }

    let id = args.provider_id;
    let clear_key = args.clear_key;
    let provider = db
        .write(move |tx| {
            let Some(mut provider) = storage::get_provider(tx, id)? else {
                return Ok(Err(HaexError::InvalidInput {
                    reason: format!("provider {id} not found"),
                }));
            };
            if provider.kind != ProviderKind::ApiKey
                || provider.adapter.as_deref() != Some(OPENAI_COMPATIBLE)
            {
                return Ok(Err(HaexError::InvalidInput {
                    reason: "only an OpenAI-compatible model server has an address and a key"
                        .into(),
                }));
            }
            if let Some(url) = base_url {
                provider.base_url = Some(url);
            }
            if let Some(key) = new_key {
                provider.credentials = Some(key);
            } else if clear_key {
                provider.credentials = None;
            }
            storage::update_provider(tx, &provider)?;
            Ok(Ok(provider))
        })
        .await??;

    // A switched-off endpoint is not contacted (FR-013); the change waits for the switch.
    let (model_count, refresh_error) = if provider.enabled {
        match do_refresh_with(db, &provider, tools, children).await {
            Ok(count) => (Some(count), None),
            Err(e) => (None, Some(format_haex_error(&e))),
        }
    } else {
        (None, None)
    };

    Ok(SetConnectionResult {
        provider: provider.into(),
        model_count,
        refresh_error,
    })
}
