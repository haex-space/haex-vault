//! The models of every provider are read again each time a vault is opened (spec 055 FR-037): a
//! model a provider offers since the user connected it (a new Claude model, a model pulled on a
//! server) shows without anyone pressing "refresh". It runs as tracked session work in the
//! background; a provider that does not answer keeps its list and never blocks opening.

use super::{do_refresh_with, storage};
use crate::cli_tools::runtime::DelegateTools;
use crate::state::AppState;
use crate::storage::providers::{ProviderCapability, ProviderKind};
use crate::vault_gate::{ChildRegistry, VaultDb};
#[cfg(test)]
pub(crate) use test_support::refresh_all;

/// [`refresh_all`] with the tools of the open vault, so a Codex account's models can be asked of
/// the installed program.
pub(crate) async fn refresh_all_with(
    db: &VaultDb,
    tools: Option<DelegateTools>,
    children: ChildRegistry,
) -> usize {
    let providers = match db.read(|r| storage::list_providers(r)).await {
        Ok(providers) => providers,
        Err(error) => {
            log::warn!("providers: the providers could not be read: {error}");
            return 0;
        }
    };
    let mut answered = 0;
    for provider in providers.into_iter().filter(|p| {
        // A provider that is switched off is not contacted (spec 121 FR-013), nor is a
        // subscription that was signed out (FR-010).
        p.is_usable() && p.kind != ProviderKind::Local && p.capability == ProviderCapability::Chat
    }) {
        // Never the error itself: a provider's answer can quote what was asked.
        match do_refresh_with(db, &provider, tools.clone(), children.clone()).await {
            Ok(_) => answered += 1,
            Err(_) => log::warn!(
                "providers: the models of provider {} could not be refreshed",
                provider.id
            ),
        }
    }
    answered
}

/// Starts reading the models of every provider of the open vault in the background.
pub fn start_after_open(app: &tauri::AppHandle, state: &AppState) {
    let Ok(db) = state.database() else {
        return;
    };
    let tools = crate::cli_tools::tools_of_open_vault(app, state).ok();
    let children = state.gate().children();
    let started = state.gate().spawn(async move {
        refresh_all_with(&db, tools, children).await;
    });
    if let Err(error) = started {
        log::warn!("providers: the models could not be refreshed: {error}");
    }
}

#[cfg(test)]
#[path = "refresh_all_test_support.rs"]
mod test_support;
