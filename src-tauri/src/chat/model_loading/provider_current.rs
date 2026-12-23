//! Checks that a provider-qualified model still belongs to the provider's current connection.

use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models as models_store;
use crate::storage::providers as providers_store;

use super::super::session::ActiveSession;

/// A synchronized endpoint change and its model refresh are separate operations. Before a turn
/// sends history to an OpenAI-compatible provider, make sure the current endpoint still lists the
/// cached provider model. User-added ids are intentionally exempt because they do not come from a
/// provider catalog.
pub(crate) async fn verify_current_provider_model(
    state: &State<'_, AppState>,
    session: &ActiveSession,
    cancel: &CancellationToken,
) -> Result<()> {
    let Some(provider_id) = session.provider_id else {
        return Ok(());
    };
    let db = active_database(state)?;
    let composite_id = session.model_id.clone();
    let (provider, row) = db
        .read(move |r| {
            Ok((
                providers_store::get_provider(r, provider_id)?,
                models_store::get_model(r, &composite_id)?,
            ))
        })
        .await?;
    let verify_live_catalog = provider.as_ref().is_some_and(|provider| {
        provider.adapter.as_deref() == Some(crate::providers::OPENAI_COMPATIBLE)
            && row
                .as_ref()
                .is_none_or(|row| row.source_kind != crate::storage::models::SourceKind::UserAdded)
    });
    if !verify_live_catalog {
        return Ok(());
    }
    // This cache may have come from the old URL when a connection change arrived by sync. Confirm
    // the new endpoint still lists the id before any conversation text is sent to it.
    let remote_id = session
        .model_id
        .split_once(':')
        .map(|(_, remote_id)| remote_id)
        .ok_or_else(|| HaexError::ModelNotFound {
            id: session.model_id.clone(),
        })?;
    let models = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(HaexError::InvalidInput {
            reason: "turn cancelled".to_owned(),
        }),
        result = session.adapter.list_models() => {
            result.map_err(crate::providers::map_adapter_error)?
        }
    };
    if !models.iter().any(|model| model.remote_id == remote_id) {
        return Err(HaexError::ModelNotFound {
            id: session.model_id.clone(),
        });
    }
    Ok(())
}
