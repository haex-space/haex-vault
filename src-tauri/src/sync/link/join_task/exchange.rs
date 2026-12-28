//! The exchange with the host once connected: the snapshot, the transfer and the wait for the host to close.

use super::resume;
use super::{
    failure_of, now_ms, Emit, JoinConfig, LinkJoin, CLOSE_TIMEOUT, MEETING_INTERVAL,
    ONLINE_TIMEOUT, RELAY_CONNECT_TIMEOUT, STREAM_TIMEOUT,
};
use crate::instances::link_vault::LinkVault;
use crate::sync::handshake::local_schema;
use crate::sync::link::address_classes::AddressClasses;
use crate::sync::link::code::LinkCode;
use crate::sync::link::error::LinkError;
use crate::sync::link::join::{self, Join, Stage};
use crate::sync::link::meeting::{self, LinkMeeting};
use crate::sync::link::path_log::{LinkTimings, Outcome as PathOutcome};
use crate::sync::link::path_watch::{relay_mode_name, DirectContext, PathWatch};
use crate::sync::link::resume_record;
use crate::sync::link::status::{LinkFailure, LinkJoinState};
use crate::sync::link::wire::AbortReason;
use crate::sync::replica::Replica;
use iroh::endpoint::Connection;
use iroh::{Endpoint, RelayMode};
use nostr_sdk::client::Client;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(super) async fn exchange(
    this: &LinkJoin,
    emit: &Emit,
    cancel: &CancellationToken,
    vault: &LinkVault,
    code: &LinkCode,
    config: &JoinConfig,
    endpoint: &Endpoint,
) -> Result<(), LinkFailure> {
    let (_, rv_pk) = code.rendezvous_keys().map_err(|_| LinkFailure::WrongCode)?;
    crate::sync::presence::ensure_crypto_provider();
    let client = Client::new();
    for url in &config.nostr_relays {
        if let Err(error) = client.add_relay(url.as_str()).await {
            log::warn!("sync: link relay {url} is not a valid URL: {error}");
        }
    }
    client.connect().and_wait(RELAY_CONNECT_TIMEOUT).await;
    // The host dials the first meeting it sees. A phone on mobile data, or the emulator of the e2e
    // suite (spec 043), is reachable only through its relay, so the meeting waits a moment for it;
    // without a reachable relay it goes out with the direct addresses alone.
    if !matches!(config.relay_mode, RelayMode::Disabled) {
        let _ = tokio::time::timeout(ONLINE_TIMEOUT, endpoint.online()).await;
    }

    let announce = async {
        loop {
            match meeting::build(&vault.keys, &LinkMeeting::new(&endpoint.addr()), &rv_pk) {
                Ok(event) => {
                    if let Err(error) = client.send_event(&event).await {
                        log::debug!("sync: the link meeting was not sent yet: {error}");
                    }
                }
                Err(error) => log::warn!("sync: the link meeting could not be built: {error}"),
            }
            tokio::time::sleep(MEETING_INTERVAL).await;
        }
    };
    let accept = async {
        loop {
            let incoming = endpoint.accept().await?;
            // The endpoint only speaks the link protocol, so nothing else
            // can arrive.
            if let Ok(connection) = incoming.await {
                return Some(connection);
            }
        }
    };
    let connection = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        _ = tokio::time::sleep(config.search_timeout) => {
            client.shutdown().await;
            return Err(LinkFailure::Expired);
        }
        _ = announce => None,
        connection = accept => connection,
    };
    client.shutdown().await;
    let connection = connection.ok_or(LinkFailure::ConnectionLost)?;

    let replica = Arc::new(Replica::new(Arc::clone(&vault.db)));
    let host_addr = crate::sync::connections::remote_addr_bytes(&connection);
    let joining = Join {
        replica: &replica,
        keys: &vault.keys,
        vault_device_uuid: vault.db.device_id(),
        code,
        name: &device_name(&replica, vault),
        schema: local_schema(),
        now_ms: now_ms(),
        host_addr: &host_addr,
    };
    let remote = *connection.remote_id().as_bytes();
    let remote_id = crate::sync::keys::hex(&remote);
    let on_stage = |stage: Stage| {
        let state = match stage {
            Stage::WaitingForConfirmation => LinkJoinState::WaitingForConfirmation {
                remote_id: remote_id.clone(),
            },
            Stage::Planned { .. } => return,
            Stage::Transferring { progress } => LinkJoinState::Transferring {
                progress,
                remote_id: remote_id.clone(),
            },
        };
        this.update(emit, state);
    };
    let started = std::time::Instant::now();
    let watch = PathWatch::start(
        Arc::clone(&this.connections),
        remote,
        DirectContext {
            offered: AddressClasses::of(endpoint.addr().ip_addrs()),
            own: AddressClasses::of(endpoint.addr().ip_addrs()),
            bound_to_one_address: crate::sync::endpoint::app_bind_addr().is_some(),
            relays: relay_mode_name(&config.relay_mode).to_string(),
        },
    );
    let mut timings = LinkTimings::default();
    let run = async {
        let (mut send, mut recv) = tokio::time::timeout(STREAM_TIMEOUT, connection.accept_bi())
            .await
            .map_err(|_| LinkError::TimedOut)?
            .map_err(|_| LinkError::TimedOut)?;
        join::run(
            &mut send,
            &mut recv,
            remote,
            &joining,
            on_stage,
            |started_at_ms| {
                // A continuation after a restart finds the main device through the same servers.
                if let Some(servers) = &config.servers {
                    vault
                        .db
                        .write(|tx| resume_record::set_servers(tx, servers))?;
                }
                // Do not continue transferring unless the vault is durable across an app exit.
                vault
                    .mark_paused(started_at_ms)
                    .map_err(|error| LinkError::PauseMarker(error.to_string()))
            },
            &mut timings,
        )
        .await
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(LinkError::Aborted(AbortReason::Cancelled)),
        result = run => result,
    };
    let ended = match &result {
        Ok(_) => PathOutcome::Linked,
        Err(LinkError::Declined) => PathOutcome::Declined,
        Err(_) => PathOutcome::Failed,
    };
    log::info!(
        "{}",
        timings.line("joining", ended, started.elapsed(), &watch.finish())
    );
    match result {
        Ok(_) => {
            wait_for_close(&connection, cancel).await;
            Ok(())
        }
        Err(error) => {
            log::info!("sync: joining ended without a link: {error}");
            vault.note_failure(&format!("joining ended without a link: {error:?}"));
            connection.close(0u32.into(), b"ended");
            // A break after the plan keeps the vault: the link is paused and continued, not lost
            // (spec 106). Anything else ends it as before.
            if resume::is_a_break(&error) && !cancel.is_cancelled() {
                match resume::record_of(&vault.db) {
                    Ok(Some(record)) => {
                        // The vault stays over a restart of the app while the link waits.
                        if let Err(error) = vault.mark_paused(record.started_at) {
                            log::warn!("sync: the paused link could not be marked: {error}");
                            return Err(LinkFailure::ConnectionLost);
                        }
                        return resume::continue_link(
                            this,
                            emit,
                            cancel,
                            &replica,
                            &vault.keys,
                            config,
                            endpoint,
                            record,
                        )
                        .await;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        log::warn!("sync: could not read the paused link record: {error}");
                        return Err(LinkFailure::CannotContinue);
                    }
                }
            }
            Err(failure_of(&error))
        }
    }
}

/// The name this installation gave itself, read back from its alias.
pub(super) fn device_name(replica: &Replica, vault: &LinkVault) -> String {
    let installation = vault.keys.device_pubkey;
    let _ = installation;
    crate::storage::query::read(replica.db(), |r| {
        use crate::storage::query::Query;
        let alias: Option<Option<String>> = r.query_row(
            "SELECT alias FROM known_devices WHERE vault_device_uuid = ?1",
            haex_crdt::rusqlite::params![vault.db.device_id().to_string()],
            |row| row.get(0),
        )?;
        Ok(alias.flatten())
    })
    .ok()
    .flatten()
    .filter(|alias| !alias.trim().is_empty())
    .unwrap_or_else(|| "HaexVault".to_string())
}

/// Gives the host the chance to finish: it closes after publishing.
pub(super) async fn wait_for_close(connection: &Connection, cancel: &CancellationToken) {
    tokio::select! {
        _ = cancel.cancelled() => connection.close(0u32.into(), b"cancelled"),
        _ = tokio::time::timeout(CLOSE_TIMEOUT, connection.closed()) => {}
    }
}
