//! Driving a join: searching for the host, resuming a paused link, binding the endpoint and reporting a failure.

use super::resume;
use super::{exchange, Emit, JoinConfig, LinkJoin, BIND_TIMEOUT};
use crate::instances::link_vault::LinkVault;
use crate::sync::connections::ConnectionRegistry;
use crate::sync::link::code::LinkCode;
use crate::sync::link::error::LinkError;
use crate::sync::link::status::{LinkFailure, LinkJoinState};
use crate::sync::link::wire::AbortReason;
use crate::sync::replica::Replica;
use crate::sync::wire::LINK_ALPN;
use iroh::endpoint::presets;
use iroh::{Endpoint, SecretKey};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(super) fn is_over(state: &LinkJoinState) -> bool {
    matches!(
        state,
        LinkJoinState::Done { .. } | LinkJoinState::Failed { .. }
    )
}

/// Search, exchange and the wait for the host's close; the error says why
/// the link did not finish.
pub(super) async fn drive(
    this: &LinkJoin,
    emit: &Emit,
    cancel: &CancellationToken,
    vault: &LinkVault,
    code: &LinkCode,
    config: &JoinConfig,
) -> Result<(), LinkFailure> {
    let endpoint = bind(vault, config, &this.connections)
        .await
        .map_err(|error| {
            log::warn!("sync: the link endpoint did not bind: {error}");
            LinkFailure::ConnectionLost
        })?;
    let result = exchange(this, emit, cancel, vault, code, config, &endpoint).await;
    endpoint.close().await;
    result
}

/// The link of a vault that was paused when the app closed: bind, then wait for the main device
/// and continue, as a link that broke off while the app ran.
pub(super) async fn drive_resume(
    this: &LinkJoin,
    emit: &Emit,
    cancel: &CancellationToken,
    vault: &LinkVault,
    config: &JoinConfig,
    record: crate::sync::link::resume_record::ResumeRecord,
) -> (Result<(), LinkFailure>, bool) {
    let endpoint = bind(vault, config, &this.connections)
        .await
        .map_err(|error| {
            log::warn!("sync: the link endpoint did not bind: {error}");
            LinkFailure::ConnectionLost
        });
    let endpoint = match endpoint {
        Ok(endpoint) => endpoint,
        Err(failure) => return (Err(failure), true),
    };
    let replica = Arc::new(Replica::new(Arc::clone(&vault.db)));
    let result = resume::continue_link(
        this,
        emit,
        cancel,
        &replica,
        &vault.keys,
        config,
        &endpoint,
        record,
    )
    .await;
    endpoint.close().await;
    (result, false)
}

/// What the user is told for a failed link.
pub(super) fn failure_of(error: &LinkError) -> LinkFailure {
    match error {
        LinkError::BadProof => LinkFailure::WrongCode,
        LinkError::Declined | LinkError::Aborted(AbortReason::Rejected) => LinkFailure::Rejected,
        LinkError::Incompatible | LinkError::Aborted(AbortReason::Incompatible) => {
            LinkFailure::Incompatible
        }
        _ => LinkFailure::ConnectionLost,
    }
}

pub(super) async fn bind(
    vault: &LinkVault,
    config: &JoinConfig,
    connections: &Arc<ConnectionRegistry>,
) -> Result<Endpoint, String> {
    let mut builder = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&vault.keys.endpoint_secret))
        .alpns(vec![LINK_ALPN.to_vec()])
        .relay_mode(config.relay_mode.clone())
        .dns_resolver(crate::sync::endpoint::dns_resolver())
        .hooks(connections.hooks());
    if let Some(addr) = config.bind_addr {
        builder = builder
            .clear_ip_transports()
            .bind_addr(addr)
            .map_err(|e| e.to_string())?;
    }
    tokio::time::timeout(BIND_TIMEOUT, builder.bind())
        .await
        .map_err(|_| "binding timed out".to_string())?
        .map_err(|e| e.to_string())
}
