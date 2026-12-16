//! The update to one profile each (spec 083 PR N, FR-036, data-model.md "Migration to one profile
//! each"): an idempotent maintenance step on open, with no marker.
//!
//! It only deletes, never writes a membership, so a device that runs it late cannot bring back what
//! another device removed:
//!
//! 1. every member row of a model goes (it has the rights of its provider's profile);
//! 2. every row of an external agent or provider that has more than one goes, so it is in "Standard"
//!    (a single row stays and is found by the column `subject`, whatever its id);
//! 3. the vault preference of the active profile goes.
//!
//! The rights of every external agent and model are computed before, by a copy of the old rules
//! local to this step ([`legacy`]), and after, by the resolver. A device whose execution deleted
//! something and finds a difference records the count in a device-local notice ([`notice`]); a
//! device that only receives the deletes records none, and a second run finds nothing to delete.

mod legacy;
pub mod notice;

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::{resolve, Subject};
use crate::mcp_server::registry::{AgentKind, AgentStatus};
use crate::storage::models;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::providers::{self, ProviderCapability};
use crate::storage::query::Query;

/// The vault preference of the active profile, which the update deletes.
pub const ACTIVE_PROFILE_KEY: &str = "agent_profile.active";

/// What one run of the step did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    /// Member rows deleted.
    pub deleted: usize,
    /// External agents and models whose rights differ from before.
    pub changed: usize,
}

/// The member rows the update deletes: those of every model and every row of an agent or provider
/// that has more than one.
fn rows_to_delete(q: &mut impl Query) -> haex_crdt::Result<Vec<String>> {
    q.query_map(
        "SELECT id FROM haex_agent_profile_members \
         WHERE subject LIKE 'model:%' \
            OR subject IN (SELECT subject FROM haex_agent_profile_members \
                           WHERE subject LIKE 'agent:%' OR subject LIKE 'provider:%' \
                           GROUP BY subject HAVING COUNT(*) > 1)",
        params![],
        |row| row.get::<_, String>(0),
    )
}

/// The subjects whose rights the notice counts: the external agents that are not blocked and the
/// chat models (the ones the pages list).
fn counted(q: &mut impl Query) -> haex_crdt::Result<Vec<Subject>> {
    let mut subjects = Vec::new();
    let agents = q.query_map(
        "SELECT id, kind, status FROM haex_mcp_agents",
        params![],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    for (id, kind, status) in agents {
        if let (Ok(id), Some(AgentKind::External), Some(status)) = (
            Uuid::parse_str(&id),
            AgentKind::parse(&kind),
            AgentStatus::parse(&status),
        ) {
            if status != AgentStatus::Blocked {
                subjects.push(Subject::Agent(id));
            }
        }
    }
    let providers = providers::list_providers(q)?;
    for model in models::list_all_models(q)? {
        let provider = providers.iter().find(|p| p.id == model.provider_id);
        let listed = match provider {
            Some(provider) => provider.capability == ProviderCapability::Chat,
            None => model.file_sha256.is_some(),
        };
        if listed {
            subjects.push(Subject::Model(model.id));
        }
    }
    Ok(subjects)
}

/// Runs the update in the caller's write. `device` is the one that records the notice.
pub fn run(tx: &mut CrdtTransaction<'_>, device: Uuid) -> haex_crdt::Result<Update> {
    let rows = rows_to_delete(tx)?;
    let active_set = preferences::get(tx, PrefScope::Vault, ACTIVE_PROFILE_KEY)?.is_some();
    if rows.is_empty() && !active_set {
        return Ok(Update::default());
    }
    let subjects = counted(tx)?;
    let mut before = Vec::with_capacity(subjects.len());
    for subject in &subjects {
        before.push(legacy::rights_of(tx, subject)?);
    }
    for id in &rows {
        tx.execute(
            "DELETE FROM haex_agent_profile_members WHERE id = ?1",
            params![id],
        )?;
    }
    preferences::delete(tx, PrefScope::Vault, ACTIVE_PROFILE_KEY)?;
    let mut changed = 0;
    for (subject, was) in subjects.iter().zip(&before) {
        if resolve::rights_of(tx, subject)? != *was {
            changed += 1;
        }
    }
    if changed > 0 {
        notice::record(tx, device, changed)?;
    }
    Ok(Update {
        deleted: rows.len(),
        changed,
    })
}
