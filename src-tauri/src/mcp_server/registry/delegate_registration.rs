//! Registers the technical identity of a delegate, either the legacy per-kind row or one for an Abo-Agent model.

use super::{get, Agent, AgentKind, AgentMode};
use haex_crdt::rusqlite::params;
use haex_crdt::{CrdtTransaction, Result};
use uuid::Uuid;

/// Registers the legacy per-kind delegate row, used when converting memberships from older vaults.
pub fn register_delegate(
    tx: &mut CrdtTransaction<'_>,
    device: Uuid,
    kind: AgentKind,
    client_name: &str,
    profile: Uuid,
    mode: AgentMode,
    now: i64,
) -> Result<Agent> {
    let id = super::super::delegates::delegate_id(device, kind);
    register_delegate_as(
        tx,
        DelegateRegistration {
            device,
            id,
            kind,
            client_name,
            profile,
            mode,
            now,
        },
    )
}

/// Registers the technical session identity for one Abo-Agent model.
pub(crate) fn register_delegate_for_model(
    tx: &mut CrdtTransaction<'_>,
    registration: DelegateModelRegistration<'_>,
) -> Result<Agent> {
    let id = super::super::delegates::model_delegate_id(
        registration.device,
        registration.kind,
        &registration.model,
    );
    register_delegate_as(
        tx,
        DelegateRegistration {
            device: registration.device,
            id,
            kind: registration.kind,
            client_name: registration.client_name,
            profile: registration.profile,
            mode: registration.mode,
            now: registration.now,
        },
    )
}

pub(crate) struct DelegateModelRegistration<'a> {
    pub(crate) device: Uuid,
    pub(crate) kind: AgentKind,
    pub(crate) model: String,
    pub(crate) client_name: &'a str,
    pub(crate) profile: Uuid,
    pub(crate) mode: AgentMode,
    pub(crate) now: i64,
}

pub(super) struct DelegateRegistration<'a> {
    pub(super) device: Uuid,
    pub(super) id: Uuid,
    pub(super) kind: AgentKind,
    pub(super) client_name: &'a str,
    pub(super) profile: Uuid,
    pub(super) mode: AgentMode,
    pub(super) now: i64,
}

pub(super) fn register_delegate_as(
    tx: &mut CrdtTransaction<'_>,
    registration: DelegateRegistration<'_>,
) -> Result<Agent> {
    let DelegateRegistration {
        device,
        id,
        kind,
        client_name,
        profile,
        mode,
        now,
    } = registration;
    let slug = super::super::delegates::slug_of(kind).unwrap_or_default();
    let renewed = tx.execute(
        "UPDATE haex_mcp_agents SET status = 'registered', permission_mode = ?3, \
         client_name = ?4, token_hash = NULL, last_seen_at = ?5 \
         WHERE id = ?1 AND vault_device_uuid = ?2",
        params![
            id.to_string(),
            device.to_string(),
            mode.as_str(),
            client_name,
            now
        ],
    )?;
    if renewed == 0 {
        tx.execute(
            "INSERT INTO haex_mcp_agents (id, vault_device_uuid, kind, slug, client_name, \
             client_version, transport, oauth_client_id, token_hash, status, permission_mode, \
             registered_at, last_seen_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, 'ipc', NULL, NULL, 'registered', ?6, ?7, ?7)",
            params![
                id.to_string(),
                device.to_string(),
                kind.as_str(),
                slug,
                client_name,
                mode.as_str(),
                now,
            ],
        )?;
    }
    crate::agent_profiles::store::set_membership(
        tx,
        &crate::agent_profiles::Subject::Agent(id),
        profile,
    )?;
    get(tx, device, id)?.ok_or_else(|| haex_crdt::rusqlite::Error::QueryReturnedNoRows.into())
}
