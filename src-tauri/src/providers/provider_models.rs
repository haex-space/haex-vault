//! What a person does with the models of a provider in its view (spec 121 FR-020 to FR-023): hide or
//! show them, add one by its identifier, rename and remove an added one. A hidden model is kept in
//! the stored list and offered nowhere (`storage::hidden_models`); an added model is a `models` row
//! of the source `user_added`, which a refresh keeps.

use tauri::State;
use uuid::Uuid;

use super::ProviderModelPayload;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::hidden_models;
use crate::storage::models::{self as models_store, IntegrityStatus, ModelRow, SourceKind};
use crate::storage::preferences::{self, PrefScope};
use crate::storage::providers::{self as storage, ProviderCapability, ProviderKind};
use crate::vault_gate::VaultDb;

/// The preference of the picker's favorites (spec 120 FR-015); a removed model leaves it.
const FAVORITES_KEY: &str = "chat.model.favorites";
/// The longest identifier or name of an added model.
pub(crate) const MODEL_TEXT_MAX_CHARS: usize = 200;

/// Hides or shows models of one provider. The ids need not be listed now: a hidden model that a
/// refresh no longer lists stays recorded.
#[tauri::command]
pub async fn set_provider_models_hidden(
    state: State<'_, AppState>,
    provider_id: Uuid,
    model_ids: Vec<String>,
    hidden: bool,
) -> Result<()> {
    let db = active_database(&state)?;
    set_hidden_in(&db, provider_id, model_ids, hidden).await
}

/// [`set_provider_models_hidden`] on a vault at hand.
pub(crate) async fn set_hidden_in(
    db: &VaultDb,
    provider_id: Uuid,
    model_ids: Vec<String>,
    hidden: bool,
) -> Result<()> {
    let prefix = format!("{provider_id}:");
    if let Some(stranger) = model_ids.iter().find(|id| !id.starts_with(&prefix)) {
        return Err(HaexError::InvalidInput {
            reason: format!("model {stranger} does not belong to provider {provider_id}"),
        });
    }
    db.write(move |tx| {
        let mut ids = hidden_models::hidden_of(tx, provider_id)?;
        for id in model_ids {
            if hidden {
                ids.insert(id);
            } else {
                ids.remove(&id);
            }
        }
        hidden_models::store(tx, provider_id, &ids)
    })
    .await
}

/// Adds a model of a provider by the identifier the provider knows it under, with an optional name.
#[tauri::command]
pub async fn add_provider_model(
    state: State<'_, AppState>,
    provider_id: Uuid,
    model_id: String,
    name: Option<String>,
) -> Result<ProviderModelPayload> {
    let db = active_database(&state)?;
    add_model_in(&db, provider_id, model_id, name).await
}

/// [`add_provider_model`] on a vault at hand.
pub(crate) async fn add_model_in(
    db: &VaultDb,
    provider_id: Uuid,
    model_id: String,
    name: Option<String>,
) -> Result<ProviderModelPayload> {
    let remote = checked_text("a model identifier", &model_id)?
        .ok_or_else(|| invalid("a model identifier is empty"))?;
    let name = checked_text("a model name", name.as_deref().unwrap_or(""))?;
    db.write(move |tx| {
        let Some(provider) = storage::get_provider(tx, provider_id)? else {
            return Ok(Err(invalid(format!("provider {provider_id} not found"))));
        };
        let remote_kind = matches!(
            provider.kind,
            ProviderKind::ApiKey | ProviderKind::CliDelegate
        );
        if !remote_kind || provider.capability != ProviderCapability::Chat {
            return Ok(Err(invalid(
                "a model is added to a model server or a subscription provider",
            )));
        }
        let id = format!("{provider_id}:{remote}");
        if models_store::get_model(tx, &id)?.is_some() {
            return Ok(Err(invalid(format!("{remote} is already listed"))));
        }
        let row = ModelRow {
            id,
            provider_id,
            name: name.unwrap_or_else(|| remote.clone()),
            context_window: None,
            fetched_at: None,
            tokenizer_repo: None,
            hf_repo: None,
            hf_filename: None,
            hf_revision: None,
            hf_revision_ref: None,
            file_sha256: None,
            integrity_status: IntegrityStatus::Unknown,
            source_kind: SourceKind::UserAdded,
            capabilities: None,
        };
        models_store::upsert_model(tx, &row)?;
        // A hidden model that a refresh stopped listing keeps its hidden entry; report it as is.
        let hidden = hidden_models::hidden_of(tx, provider_id)?.contains(&row.id);
        Ok(Ok(ProviderModelPayload::of(row, hidden)))
    })
    .await?
}

/// Renames a model the person added.
#[tauri::command]
pub async fn rename_provider_model(
    state: State<'_, AppState>,
    model_id: String,
    name: String,
) -> Result<()> {
    let db = active_database(&state)?;
    rename_model_in(&db, model_id, name).await
}

/// [`rename_provider_model`] on a vault at hand.
pub(crate) async fn rename_model_in(db: &VaultDb, model_id: String, name: String) -> Result<()> {
    let name =
        checked_text("a model name", &name)?.ok_or_else(|| invalid("a model name is empty"))?;
    let changed = db
        .write(move |tx| models_store::rename_user_added(tx, &model_id, &name))
        .await?;
    added_only(changed)
}

/// Removes a model the person added, from the stored list, the hidden list and the favorites.
#[tauri::command]
pub async fn remove_provider_model(state: State<'_, AppState>, model_id: String) -> Result<()> {
    let db = active_database(&state)?;
    remove_model_in(&db, model_id).await
}

/// [`remove_provider_model`] on a vault at hand.
pub(crate) async fn remove_model_in(db: &VaultDb, model_id: String) -> Result<()> {
    let removed = db
        .write(move |tx| {
            let Some(row) = models_store::get_model(tx, &model_id)? else {
                return Ok(0);
            };
            let changed = models_store::delete_user_added(tx, &model_id)?;
            if changed > 0 {
                let mut hidden = hidden_models::hidden_of(tx, row.provider_id)?;
                if hidden.remove(&model_id) {
                    hidden_models::store(tx, row.provider_id, &hidden)?;
                }
                leave_favorites(tx, &model_id)?;
            }
            Ok(changed)
        })
        .await?;
    added_only(removed)
}

/// Takes a model id out of the favorites list, if it is in it.
fn leave_favorites(
    tx: &mut haex_crdt::CrdtTransaction<'_>,
    model_id: &str,
) -> haex_crdt::Result<()> {
    let Some(raw) = preferences::get(tx, PrefScope::Vault, FAVORITES_KEY)? else {
        return Ok(());
    };
    let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) else {
        return Ok(());
    };
    if !list.iter().any(|id| id == model_id) {
        return Ok(());
    }
    let kept: Vec<&String> = list.iter().filter(|id| id.as_str() != model_id).collect();
    let text = serde_json::to_string(&kept)
        .map_err(|e| haex_crdt::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    preferences::insert_or_update(tx, PrefScope::Vault, FAVORITES_KEY, &text)?;
    Ok(())
}

fn added_only(changed: usize) -> Result<()> {
    if changed == 0 {
        return Err(invalid("only a model you added can be changed here"));
    }
    Ok(())
}

/// A trimmed text with its length limit, or `None` when it is empty.
fn checked_text(what: &str, text: &str) -> Result<Option<String>> {
    let text = text.trim();
    if text.chars().count() > MODEL_TEXT_MAX_CHARS {
        return Err(invalid(format!(
            "{what} has at most {MODEL_TEXT_MAX_CHARS} characters"
        )));
    }
    if text.chars().any(char::is_control) {
        return Err(invalid(format!("{what} holds a control character")));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

fn invalid(reason: impl Into<String>) -> HaexError {
    HaexError::InvalidInput {
        reason: reason.into(),
    }
}
