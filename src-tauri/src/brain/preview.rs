//! What the question before one of the user's decisions about the knowledge base shows instead of
//! the ids in the call: the two claims of a disagreement with their sources and an earlier decision,
//! or the address of a source. Read from the vault, never taken from what the model says.

use brain_core::actor::Actor;
use brain_core::ids::{DisagreementId, SourceId};
use brain_core::lang::{TermTable, Vocabulary};
use brain_kb::{json, read, Env, KbResult};
use brain_store::db::Transactions;
use brain_store::source_repo;
use serde_json::Value;
use tauri::{AppHandle, State};
use uuid::Uuid;

use super::ports;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;

fn failed(error: impl std::fmt::Display) -> HaexError {
    HaexError::Io {
        reason: format!("knowledge-base preview: {error}"),
    }
}

/// The disagreement `id` as `brain_disagreements` shows it, open or settled; `None` when there is
/// none.
pub(crate) fn disagreement(
    db: &impl Transactions,
    env: &Env<'_>,
    id: DisagreementId,
) -> KbResult<Option<Value>> {
    // ponytail: reads every disagreement to show one; a lookup by id in brain-kb when that is slow.
    let mut views =
        Transactions::read(db, |r| read::all_disagreements(r, env, &Actor::User, None))?;
    views.retain(|view| view.disagreement.id == id);
    let found = json::disagreements_json(&views)["disagreements"]
        .get(0)
        .cloned();
    Ok(found)
}

/// Puts the word of each controlled term (`{"kind": "term", "value": "mass"}`) in the place of its
/// id; a term the table does not know keeps it.
pub(crate) fn in_words(value: &mut Value, terms: &TermTable) {
    if value["kind"] == "term" {
        let word = value["value"]
            .as_str()
            .and_then(|id| terms.find(id))
            .and_then(|term| term.forms.first());
        if let Some(word) = word {
            value["value"] = Value::from(word.as_str());
            return;
        }
    }
    match value {
        Value::Object(fields) => fields.values_mut().for_each(|v| in_words(v, terms)),
        Value::Array(items) => items.iter_mut().for_each(|v| in_words(v, terms)),
        _ => {}
    }
}

/// The disagreement `brain_decide` is about to settle, its terms in the words of `language`, or in
/// English where the vocabulary does not have that language.
#[tauri::command]
pub async fn brain_disagreement_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    language: String,
) -> Result<Option<Value>> {
    let db = active_database(&state)?;
    let vault = state.active_name()?.ok_or(HaexError::VaultClosed)?;
    let ports = ports::open(&app, &db, &vault).await.map_err(failed)?;
    // The ports hold a blocking client: they are used and dropped off the async runtime.
    tauri::async_runtime::spawn_blocking(move || {
        let mut shown =
            disagreement(&db, &ports.env(), DisagreementId::from_uuid(id)).map_err(failed)?;
        let vocabulary = Vocabulary::builtin().map_err(failed)?;
        let data = vocabulary
            .language(&language)
            .or_else(|_| vocabulary.language("en"))
            .map_err(failed)?;
        if let Some(claims) = shown.as_mut().and_then(|view| view.get_mut("claims")) {
            in_words(claims, &data.terms);
        }
        Ok(shown)
    })
    .await
    .map_err(failed)?
}

/// The address of the source `brain_rate_source` or `brain_keep_full_copy` names.
#[tauri::command]
pub async fn brain_source_preview(state: State<'_, AppState>, id: Uuid) -> Result<String> {
    let db = active_database(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        Transactions::read(&db, |r| source_repo::source(r, SourceId::from_uuid(id)))
            .map(|source| source.locator)
            .map_err(failed)
    })
    .await
    .map_err(failed)?
}
