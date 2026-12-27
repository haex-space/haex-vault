//! The model of the running turn, for a tool that asks it something of its own (the knowledge base
//! at an intake, haex-brain T088). While its tools run the model of a turn is idle, so the tool asks
//! it directly. A model job cannot do that: it waits until no turn runs, and the turn waits for its
//! tool. Outside a turn there is none.

use std::future::Future;
use std::sync::Arc;

use crate::adapters::ProviderAdapter;
use crate::chat::session::ActiveSession;
use crate::storage::providers::ProviderKind;

tokio::task_local! {
    static MODEL: TurnModel;
}

#[derive(Clone)]
pub struct TurnModel {
    pub adapter: Arc<dyn ProviderAdapter>,
    /// The model's name in a request to `adapter`.
    pub request_model_id: String,
}

/// Runs `work` with the model of `session` at hand. An Abo-Agent runs whole sessions with tools of
/// its own and is no model to ask, so with one `work` runs as it is.
pub async fn within<F: Future>(
    session: &ActiveSession,
    request_model_id: &str,
    work: F,
) -> F::Output {
    match session.provider_kind {
        ProviderKind::CliDelegate => work.await,
        ProviderKind::Local | ProviderKind::ApiKey => {
            let model = TurnModel {
                adapter: Arc::clone(&session.adapter),
                request_model_id: request_model_id.to_owned(),
            };
            MODEL.scope(model, work).await
        }
    }
}

/// The model of the turn the running call belongs to, if any.
pub fn current() -> Option<TurnModel> {
    MODEL.try_with(Clone::clone).ok()
}
