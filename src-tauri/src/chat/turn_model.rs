//! The model a turn answers with (spec 068 T012, research R2).
//!
//! `ChatState::session` is the model of the conversation that is open in the window: the window
//! loads it when a conversation opens (`use_session_model`), and a pick in the model menu replaces
//! it. A turn must not depend on it staying that way: while conversation A answers, the person opens
//! conversation B and picks another cloud model there, and a send to A from the voice assistant, from
//! another window or from the agent-control server would read B's model. So a turn resolves its
//! adapter from the model of *its own conversation* when it starts, and holds it until it ends.
//!
//! - A conversation whose model is a provider's (or a delegate's) gets an adapter of its own,
//!   unless the open model already is that one.
//! - A conversation whose model is a local one uses the engine in memory when it is that model: the
//!   local model is one for all conversations, a second one is not loaded beside it.
//! - Anything else (a new conversation, a model that cannot be built any more) uses the model of
//!   the open session, as before.

use tauri::{AppHandle, State};
use uuid::Uuid;

use super::delegate_context::delegate_chat_context;
use super::model_loading::load_api_key_model;
use super::session::{ActiveSession, ChatState};
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::chat_threads as thread_store;
use crate::storage::models as models_store;
use crate::storage::providers as providers_store;
use tokio::sync::OwnedMutexGuard;
use tokio_util::sync::CancellationToken;

/// Where a turn takes its session from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TurnModel {
    /// The model of the open session.
    Open,
    /// An adapter built for this provider model (`<provider>:<id>`).
    Provider(String),
    /// The local engine in memory, when it is this model.
    Local(String),
}

/// Decides where a turn takes its model from, given the model its conversation answered with last
/// (`None` for a new conversation) and the open session's model.
pub(crate) fn decide(thread_model: Option<&str>, open: Option<&str>) -> TurnModel {
    match thread_model.filter(|id| !id.is_empty()) {
        Some(id) if open == Some(id) => TurnModel::Open,
        Some(id) if id.contains(':') => TurnModel::Provider(id.to_string()),
        Some(id) => TurnModel::Local(id.to_string()),
        None => TurnModel::Open,
    }
}

/// The provider a composite model id (`<provider>:<remote>`) belongs to; none for a local model.
pub(crate) fn provider_of(model_id: &str) -> Option<Uuid> {
    model_id
        .split_once(':')
        .and_then(|(provider, _)| Uuid::parse_str(provider).ok())
}

/// A new turn is refused for a model whose provider is switched off (spec 121 FR-013) or whose
/// subscription is signed out (FR-010): it is not started or contacted, whichever session would
/// carry the turn, even one that was loaded before and still holds its own copy of the sign-in. A
/// turn that already runs is not asked. The error names the model, as for one that is gone.
async fn refuse_if_unusable(
    state: &State<'_, AppState>,
    model_id: &str,
    provider_id: Option<Uuid>,
) -> Result<()> {
    let Some(provider_id) = provider_id else {
        return Ok(());
    };
    let db = active_database(state)?;
    let unusable = db
        .read(move |r| {
            Ok(providers_store::get_provider(r, provider_id)?.is_some_and(|p| !p.is_usable()))
        })
        .await?;
    if unusable {
        return Err(HaexError::ModelNotFound {
            id: model_id.to_string(),
        });
    }
    Ok(())
}

async fn hold_provider_update(
    chat: &ChatState,
    provider_id: Uuid,
    cancel: &CancellationToken,
) -> Result<OwnedMutexGuard<()>> {
    let update = chat.provider_connection_update_lock(provider_id);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(HaexError::InvalidInput {
            reason: "turn cancelled".to_owned(),
        }),
        guard = update.lock_owned() => Ok(guard),
    }
}

/// The session a turn in `thread_id` (`None`: a new conversation) runs with.
pub(crate) async fn session_for_turn(
    app: &AppHandle,
    state: &State<'_, AppState>,
    chat: &ChatState,
    thread_id: Option<Uuid>,
    cancel: &CancellationToken,
) -> Result<ActiveSession> {
    let thread_model = match thread_id {
        Some(id) => {
            let db = active_database(state)?;
            db.read(move |r| Ok(thread_store::get_thread(r, id)?.and_then(|t| t.last_model_id)))
                .await?
        }
        None => None,
    };
    // Lock only the provider this conversation selects. A turn for a conversation with its own
    // provider model must not wait behind an unrelated model selected in the open window.
    // Re-read the open session after a lock wait, since model publication can change it meanwhile.
    let mut held_provider_id = None;
    let mut _provider_update = None;
    let open = loop {
        let open = lock_or_recover(&chat.session).clone();
        let decision = decide(
            thread_model.as_deref(),
            open.as_ref().map(|session| session.model_id.as_str()),
        );
        let needed = match decision {
            TurnModel::Open => open.as_ref().and_then(|session| session.provider_id),
            TurnModel::Provider(id) => provider_of(&id),
            TurnModel::Local(_) => None,
        };
        if needed == held_provider_id {
            break open;
        }
        _provider_update = None;
        held_provider_id = needed;
        if let Some(provider_id) = needed {
            _provider_update = Some(hold_provider_update(chat, provider_id, cancel).await?);
        }
    };

    // The switch is read when the turn starts: a thread whose model sits behind a switched-off
    // provider must not fall back to the open model, and the open model itself must not be reused.
    if let Some(model_id) = thread_model.as_deref().filter(|id| !id.is_empty()) {
        refuse_if_unusable(state, model_id, provider_of(model_id)).await?;
    }
    let decision = decide(
        thread_model.as_deref(),
        open.as_ref().map(|s| s.model_id.as_str()),
    );
    let is_open_decision = matches!(&decision, TurnModel::Open);
    let own = match decision {
        TurnModel::Open => None,
        TurnModel::Local(id) => chat.session_for_local_model(&id),
        TurnModel::Provider(id) => match id.split_once(':') {
            Some((provider, _)) => {
                let provider_id =
                    Uuid::parse_str(provider).map_err(|_| HaexError::InvalidInput {
                        reason: format!("bad composite model id: {id}"),
                    })?;
                let context = delegate_chat_context(app, state, chat)?;
                match load_api_key_model(state, &id, provider, Some(context)).await {
                    Ok(session) => Some(session),
                    // The saved model can disappear from the catalog while opening has resolved
                    // the conversation to a usable last-picked model. A second database check
                    // distinguishes that stale selection from a transient load error.
                    Err(error @ HaexError::ModelNotFound { .. }) => {
                        let db = active_database(state)?;
                        let lookup_id = id.clone();
                        let still_cataloged = db
                            .read(move |r| Ok(models_store::get_model(r, &lookup_id)?.is_some()))
                            .await?;
                        if still_cataloged {
                            return Err(error);
                        }
                        None
                    }
                    // An enabled provider can still fail adapter construction (for example, its
                    // saved connection is malformed). Opening may already have loaded the
                    // conversation's usable fallback model; keep it for this turn as before.
                    Err(HaexError::InvalidInput { .. }) => {
                        refuse_if_unusable(state, &id, Some(provider_id)).await?;
                        None
                    }
                    Err(error) => return Err(error),
                }
            }
            None => {
                return Err(HaexError::InvalidInput {
                    reason: format!("invalid provider model id: {id}"),
                });
            }
        },
    };
    let session = if own.is_none() && !is_open_decision {
        // A missing conversation model may use the open session observed before its lookup, but it
        // must not inherit a different conversation's model if the window changed while the lookup
        // was pending. Re-read only to get a reloaded adapter for the same model after a connection
        // edit; the provider update lock serializes that edit.
        let Some(expected) = open.as_ref() else {
            return Err(HaexError::InvalidInput {
                reason: "no model loaded".into(),
            });
        };
        let needed = expected.provider_id;
        if needed != held_provider_id {
            _provider_update = None;
            if let Some(provider_id) = needed {
                _provider_update = Some(hold_provider_update(chat, provider_id, cancel).await?);
            }
        }
        let current = lock_or_recover(&chat.session).clone();
        match current {
            Some(current)
                if expected.model_id == current.model_id
                    && expected.provider_id == current.provider_id =>
            {
                Some(current)
            }
            // A captured local adapter has no replaceable address or credential. Keep this send on
            // that valid snapshot if another conversation changed the window while lookup waited.
            _ if expected.provider_id.is_none() => Some(expected.clone()),
            _ => {
                return Err(HaexError::InvalidInput {
                    reason: "the open model changed while the conversation was starting; try again"
                        .into(),
                });
            }
        }
    } else {
        own.or(open)
    }
    .ok_or_else(|| HaexError::InvalidInput {
        reason: "no model loaded".into(),
    })?;
    refuse_if_unusable(state, &session.model_id, session.provider_id).await?;
    // Keep the adapter already loaded in the open session. Local connection edits reload it while
    // holding the provider update lock; a synced address change must not silently redirect an
    // existing conversation or its credentials to a new endpoint during turn admission.
    Ok(session)
}
