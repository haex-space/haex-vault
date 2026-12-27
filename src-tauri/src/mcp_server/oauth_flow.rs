//! The OAuth steps of the HTTP way that reach the window and the database (spec 021 US1, T094,
//! contracts/http-auth.md): an authorization asks the registration dialog, as on the program way;
//! a grant registers the agent with a fresh refresh token as its credential, handed out once by the
//! code exchange; a refresh rotates it; an expired, revoked or blocked agent gets no token.

use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::connection::now_millis;
use super::manage;
use super::oauth::{Client, Decision, OAuthError, OAuthState};
use super::oauth_rows::{self, Authorized};
use super::prompts::{
    PromptClosed, PromptClosedReason, RegistrationDecision, RegistrationQuestion,
};
use super::registry::{self, AgentStatus, Credential, Transport};
use super::server::{Core, Notice};
use crate::agent_profiles::choices;
use crate::prompt_park::PromptEnd;

/// Asks the window about the authorization `pending` of `client` and settles it.
pub(super) async fn decide(
    core: Arc<Core>,
    oauth: Arc<OAuthState>,
    pending: String,
    client: Client,
) {
    let (decision, refresh) = match ask(&core, &oauth, &pending, &client).await {
        Some((agent, refresh)) => (Decision::Granted { agent }, Some(refresh)),
        None => (Decision::Denied, None),
    };
    oauth.settle(&pending, decision, refresh);
}

/// Resolves when nobody waits for the dialog any more (spec 126 FR-032): the browser page is gone,
/// or the user turned the access from outside off.
async fn page_gone(core: &Core, oauth: &OAuthState, pending: &str) {
    let silence = core.limits.page_silence;
    while core.external() && !oauth.page_gone(pending, silence, Instant::now()) {
        tokio::time::sleep((silence / 10).min(Duration::from_secs(1))).await;
    }
}

/// The registered agent and its credential, or `None` when the user or a block declined or the
/// dialog ended without an answer.
async fn ask(
    core: &Arc<Core>,
    oauth: &OAuthState,
    pending: &str,
    client: &Client,
) -> Option<(Uuid, Credential)> {
    let slug = oauth_rows::slug_of(client.name.as_deref());
    let client_name = client.name.clone().unwrap_or_else(|| slug.clone());
    let device = core.device;
    if core.declined(&slug, Transport::Http) {
        return None;
    }
    let lookup = slug.clone();
    let (blocked, previous) = match core
        .db
        .read(move |q| {
            Ok((
                registry::is_blocked(q, device, &lookup, Transport::Http)?,
                oauth_rows::previous(q, device, &lookup)?,
            ))
        })
        .await
    {
        Ok(found) => found,
        Err(error) => {
            log::warn!("mcp server: could not look up an HTTP agent: {error}");
            return None;
        }
    };
    if blocked {
        return None;
    }
    // One dialog per slug; another authorization of the same client waits for none.
    let _ticket = core.gate.try_open(&slug)?;
    let retained = previous
        .as_ref()
        .map(|previous| crate::agent_profiles::Subject::Agent(previous.id));
    let choices = match core
        .db
        .read(move |q| choices::choices(q, retained.as_ref()))
        .await
    {
        Ok(choices) => choices,
        Err(error) => {
            log::warn!("mcp server: could not read the agent profiles: {error}");
            return None;
        }
    };
    let question = RegistrationQuestion {
        slug: slug.clone(),
        client_name: client_name.clone(),
        client_version: None,
        transport: Transport::Http,
        rights: choices.rights,
        profiles: choices.profiles,
        profile_id: choices.selected.to_string(),
    };
    let mut request_id = String::new();
    let answer = {
        let asking = core
            .prompts
            .ask(&question, &core.token, |id| request_id = id.to_owned());
        tokio::select! {
            answer = asking => answer,
            () = page_gone(core, oauth, pending) => Err(PromptEnd::Cancelled),
        }
    };
    let reason = match &answer {
        Ok(_) => PromptClosedReason::Answered,
        Err(_) => PromptClosedReason::Cancelled,
    };
    (core.notify)(Notice::PromptClosed(PromptClosed { request_id, reason }));
    // Only the user's answer mutes a name: any local program can register under another client's
    // name on the loopback port and let the dialog run out (issue #1336, SEC-5).
    let Ok(answer) = answer else {
        return None;
    };
    if answer.decision == RegistrationDecision::Deny {
        if answer.decision == RegistrationDecision::Deny && answer.remember {
            let (blocked_slug, name, now) = (slug.clone(), client_name.clone(), now_millis());
            if let Err(error) = core
                .db
                .write(move |tx| {
                    registry::block(tx, device, &blocked_slug, &name, Transport::Http, now)
                })
                .await
            {
                log::warn!("mcp server: could not remember a block: {error}");
            }
        }
        core.decline(&slug, Transport::Http);
        (core.notify)(Notice::Changed);
        return None;
    }
    if !core.external() {
        return None;
    }
    let refresh = match Credential::generate() {
        Ok(refresh) => refresh,
        Err(error) => {
            log::warn!("mcp server: no random source for a credential: {error}");
            return None;
        }
    };
    let digest = registry::hash(refresh.as_str());
    let authorized = Authorized {
        slug,
        client_name,
        client_id: client.id.clone(),
    };
    // The page may have got its refusal since the last look; then nothing is stored.
    if !oauth.claim(pending, core.limits.page_silence, Instant::now()) {
        return None;
    }
    let previous_id = previous.map(|agent| agent.id);
    let _agent_guard = match previous_id {
        Some(id) => Some(core.live.synchronize(id).await),
        None => None,
    };
    let profile = answer.profile_id;
    let now = now_millis();
    let stored = core
        .db
        .write(move |tx| {
            oauth_rows::authorize(tx, device, previous_id, &authorized, &digest, profile, now)
        })
        .await;
    (core.notify)(Notice::Changed);
    match stored {
        // An earlier authorization's connections take the profile just chosen from the table feed
        // (spec 083 R5).
        Ok(Some(agent)) => Some((agent.id, refresh)),
        Ok(None) => None,
        Err(error) => {
            log::warn!("mcp server: could not store an authorization: {error}");
            None
        }
    }
}

/// A token response: a fresh access token and the refresh token to keep.
#[derive(Debug)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

/// `grant_type=refresh_token`: the agent behind the refresh token, still registered, not expired
/// and authorized for `client_id`, gets a new access token and a rotated refresh token.
pub(super) async fn refresh(
    core: &Arc<Core>,
    oauth: &OAuthState,
    refresh: &str,
    client_id: &str,
) -> Result<Tokens, OAuthError> {
    let device = core.device;
    let credential = refresh.to_owned();
    let found = core
        .db
        .read(move |q| {
            let Some(agent) = registry::find_by_credential(q, device, &credential)? else {
                return Ok(None);
            };
            let client = oauth_rows::client_of(q, device, agent.id)?;
            Ok(Some((agent, client)))
        })
        .await
        .map_err(|_| OAuthError::InvalidGrant)?;
    let Some((agent, client)) = found else {
        return Err(OAuthError::InvalidGrant);
    };
    if client.as_deref() != Some(client_id) {
        return Err(OAuthError::InvalidGrant);
    }
    let now = now_millis();
    if manage::is_expired(&agent, now) {
        let id = agent.id;
        if core
            .db
            .write(move |tx| manage::expire(tx, device, id))
            .await
            .is_ok()
        {
            (core.notify)(Notice::Changed);
        }
        return Err(OAuthError::InvalidGrant);
    }
    if agent.status != AgentStatus::Registered {
        return Err(OAuthError::InvalidGrant);
    }
    let next = Credential::generate().map_err(|_| OAuthError::TooMany)?;
    let (old_hash, new_hash, id) = (
        registry::hash(refresh),
        registry::hash(next.as_str()),
        agent.id,
    );
    let rotated = core
        .db
        .write(move |tx| oauth_rows::rotate(tx, device, id, &old_hash, &new_hash, now))
        .await
        .map_err(|_| OAuthError::InvalidGrant)?;
    if !rotated {
        return Err(OAuthError::InvalidGrant);
    }
    Ok(Tokens {
        access: oauth.issue_access(agent.id, Instant::now())?,
        refresh: next.into_string(),
    })
}

/// Whether the agent of an access token is still registered (a revocation removes the row).
pub(super) async fn still_registered(core: &Arc<Core>, agent: Uuid) -> bool {
    let device = core.device;
    matches!(
        core.db.read(move |q| registry::get(q, device, agent)).await,
        Ok(Some(found)) if found.status == AgentStatus::Registered
    )
}
