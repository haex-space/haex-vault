//! The decisions without "remember": what a client may do until the bridge stops or the vault closes.

use super::super::declaration::BridgeAccess;
use super::{Approval, ClientIdentity};
use std::collections::{HashMap, HashSet};

/// A decision until the bridge stops or the vault closes (FR-009).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionApproval {
    pub identity: ClientIdentity,
    pub approval: Approval,
    pub decided_at: i64,
}

/// The decisions without "remember".
#[derive(Debug, Default)]
pub struct SessionDecisions {
    pub(super) allowed: HashMap<String, SessionApproval>,
    pub(super) blocked: HashMap<String, (ClientIdentity, i64)>,
    /// Writing allowed once without "remember", with the default tag for new entries (FR-015).
    pub(super) write_allowed: HashMap<String, Option<String>>,
    /// Writing declined without "remember" (FR-015).
    pub(super) write_denied: HashSet<String>,
}

impl SessionDecisions {
    pub fn allow(&mut self, entry: SessionApproval) {
        self.reset_write(&entry.identity.client_id);
        self.blocked.remove(&entry.identity.client_id);
        self.allowed.insert(entry.identity.client_id.clone(), entry);
    }

    pub fn block(&mut self, identity: ClientIdentity, now: i64) {
        self.reset_write(&identity.client_id);
        self.allowed.remove(&identity.client_id);
        self.blocked
            .insert(identity.client_id.clone(), (identity, now));
    }

    /// Forgets everything about one client; `true` when there was something.
    pub fn forget(&mut self, client_id: &str) -> bool {
        let allowed = self.revoke(client_id);
        let blocked = self.unblock(client_id);
        allowed || blocked
    }

    /// Forgets the approval and the answers about writing (FR-011); `true` when it was approved.
    pub fn revoke(&mut self, client_id: &str) -> bool {
        self.reset_write(client_id);
        self.allowed.remove(client_id).is_some()
    }

    /// Lifts a block; `true` when the client was blocked.
    pub fn unblock(&mut self, client_id: &str) -> bool {
        self.blocked.remove(client_id).is_some()
    }

    /// Forgets this session's answers about writing, after the user changed the approval.
    pub fn reset_write(&mut self, client_id: &str) {
        self.write_allowed.remove(client_id);
        self.write_denied.remove(client_id);
    }

    /// Lets a read-only client write until the bridge stops (FR-015).
    pub fn allow_write(&mut self, client_id: &str, default_tag: Option<String>) {
        self.write_denied.remove(client_id);
        self.write_allowed.insert(client_id.to_owned(), default_tag);
    }

    /// Declines writing for a client until the bridge stops (FR-015).
    pub fn deny_write(&mut self, client_id: &str) {
        self.write_allowed.remove(client_id);
        self.write_denied.insert(client_id.to_owned());
    }

    /// The approval with this session's answers about writing applied.
    pub fn effective(&self, client_id: &str, approval: Approval) -> Approval {
        match self.write_allowed.get(client_id) {
            Some(default_tag) if approval.access == BridgeAccess::Read => Approval {
                access: BridgeAccess::ReadWrite,
                default_tag: default_tag.clone().or(approval.default_tag),
                ..approval
            },
            _ => Approval {
                write_denied: approval.write_denied || self.write_denied.contains(client_id),
                ..approval
            },
        }
    }

    pub fn allowed(&self, client_id: &str) -> Option<&SessionApproval> {
        self.allowed.get(client_id)
    }

    pub fn allowed_mut(&mut self, client_id: &str) -> Option<&mut SessionApproval> {
        self.allowed.get_mut(client_id)
    }

    pub fn is_blocked(&self, client_id: &str) -> bool {
        self.blocked.contains_key(client_id)
    }

    pub fn all_allowed(&self) -> impl Iterator<Item = &SessionApproval> {
        self.allowed.values()
    }

    pub fn all_blocked(&self) -> impl Iterator<Item = &(ClientIdentity, i64)> {
        self.blocked.values()
    }
}
