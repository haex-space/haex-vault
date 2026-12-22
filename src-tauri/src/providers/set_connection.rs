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
use crate::chat::model_loading::load_api_key_model;
use crate::chat::session::ChatState;
use crate::cli_tools::runtime::DelegateTools;
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;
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
    chat: State<'_, ChatState>,
    args: SetConnectionArgs,
) -> Result<SetConnectionResult> {
    let db = active_database(&state)?;
    let tools = crate::cli_tools::tools_of_open_vault(&app, &state).ok();
    let children = state.gate().children();
    let provider_id = args.provider_id;
    let update_lock = chat.provider_connection_update_lock(provider_id);
    let _update = update_lock.lock().await;
    let result = state
        .gate()
        .run(set_connection_with(&db, args, tools, children))
        .await??;
    reload_open_session(&state, &chat, provider_id).await;
    Ok(result)
}

/// The loaded chat session holds an adapter built from the connection it was loaded with: the next
/// turn would still send the old key to the old address. It is built again from the stored row; if
/// that no longer works (the model is gone from the new address) the session is dropped, so the
/// next turn does not run on a connection the person replaced.
async fn reload_open_session(
    state: &State<'_, AppState>,
    chat: &State<'_, ChatState>,
    provider_id: Uuid,
) {
    let open = lock_or_recover(&chat.session).clone();
    let Some(open) = open.filter(|open| open.provider_id == Some(provider_id)) else {
        return;
    };
    let fresh = load_api_key_model(state, &open.model_id, &provider_id.to_string(), None)
        .await
        .ok();
    let retired = {
        let mut session = lock_or_recover(&chat.session);
        // Only the session that was seen: another model may have been loaded meanwhile.
        if session
            .as_ref()
            .is_some_and(|now| {
                now.model_id == open.model_id && now.provider_id == Some(provider_id)
            })
        {
            std::mem::replace(&mut *session, fresh)
        } else {
            None
        }
    };
    drop(retired);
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
    let (provider, previous_key) = db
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
            let previous_key = provider.credentials.clone();
            // Only the columns that change are written: a whole-row update would stamp the switch
            // and the names too and, synced, overwrite a change another device made to them.
            if let Some(url) = base_url {
                if provider.base_url.as_deref() != Some(url.as_str()) {
                    storage::set_base_url(tx, id, &url)?;
                }
                provider.base_url = Some(url);
            }
            if let Some(key) = new_key {
                if provider.credentials.as_deref() != Some(key.as_slice()) {
                    storage::update_credentials(tx, id, &key)?;
                }
                provider.credentials = Some(key);
            } else if clear_key {
                if provider.credentials.is_some() {
                    storage::clear_credentials(tx, id)?;
                }
                provider.credentials = None;
            }
            Ok(Ok((provider, previous_key)))
        })
        .await??;

    // A switched-off endpoint is not contacted (FR-013); the change waits for the switch.
    let (model_count, refresh_error) = if provider.enabled {
        match do_refresh_with(db, &provider, tools, children).await {
            Ok(count) => (Some(count), None),
            Err(e) => {
                // A server may echo the key it was sent in its error body; it must not reach a toast.
                let secrets = [previous_key.as_deref(), provider.credentials.as_deref()];
                (None, Some(redact(&format_haex_error(&e), &secrets)))
            }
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

/// The shortest key worth hiding by text: a shorter one would garble ordinary words.
const REDACT_MIN_BYTES: usize = 6;

/// `text` with every occurrence of any of `secrets` (access keys) replaced by an ellipsis.
fn redact(text: &str, secrets: &[Option<&[u8]>]) -> String {
    let mut out = text.to_owned();
    for secret in secrets.iter().flatten() {
        if let Ok(secret) = std::str::from_utf8(secret) {
            let secret = secret.trim();
            if secret.len() >= REDACT_MIN_BYTES {
                out = out.replace(secret, "…");
            }
        }
    }
    out
}
