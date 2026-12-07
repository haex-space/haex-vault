//! The copy of a session (contracts/seams.md, "Host line format"): an agent may say with a `copy`
//! line that its session is a copy of another, for example when a resume started a new session.
//! The host takes the first eligible such line of a session without a parent if the parent is
//! another session on this host and the link makes no cycle: it sets `parent_id` and appends
//! `linked` in one transaction. An ineligible line stays raw and does not prevent a later eligible
//! line from linking the session; after a link, every further `copy` line stays raw.

use serde_json::json;

use super::agent::Line;
use super::sessions::Sessions;
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::MessageType;

/// Whether session `id` may become a copy of `parent`: it has no parent yet, `parent` exists, and
/// `id` is not `parent` nor one of its ancestors.
fn may_link(tx: &Tx<'_>, id: &str, parent: &str) -> Result<bool, StoreError> {
    let Some(session) = tx.session(id)? else {
        return Err(StoreError::Corrupt("a session to link does not exist"));
    };
    if session.parent_id.is_some() || parent == id {
        return Ok(false);
    }
    let Some(mut ancestor) = tx.session(parent)? else {
        return Ok(false);
    };
    // The links are acyclic and `id` has no parent, so the walk ends.
    while let Some(up) = ancestor.parent_id {
        if up == id {
            return Ok(false);
        }
        match tx.session(&up)? {
            Some(row) => ancestor = row,
            None => break,
        }
    }
    Ok(true)
}

impl Sessions {
    /// Takes the `copy` line of session `id`, or keeps it as a `raw` step.
    pub(crate) fn record_copy(&self, id: &str, parent: &str) -> Result<(), StoreError> {
        let now = self.now();
        let linked = self.store().transaction(|tx| {
            if !may_link(tx, id, parent)? {
                return Ok(false);
            }
            if !tx.set_parent(id, parent)? {
                return Err(StoreError::Corrupt("a session without a parent kept none"));
            }
            let body = json!({ "parentId": parent });
            self.append(tx, id, MessageType::Linked, &body, now)?;
            Ok(true)
        })?;
        if !linked {
            let line = json!({ "t": "copy", "parentSession": parent }).to_string();
            return self.record_step(id, &Line::Raw(line));
        }
        self.wake();
        Ok(())
    }
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
