//! What the access rules and callers from outside may see of the entries: stored state, trashed ids and the headers in scope.

use super::super::access::{sees_owned, Caller, ItemState};
use super::super::kind::{EntryType, Kinds};
use super::super::model::{AgentHeader, ItemHeader};
use super::super::tags;
use super::load_headers;
use crate::error::Result;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use std::collections::{HashMap, HashSet};

/// What the access rules need about a stored entry, owned; [`StoredState::view`] lends it as an
/// [`ItemState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredState {
    pub tags: Vec<String>,
    /// Its folder is the trash or below it.
    pub in_trash: bool,
    /// The haex-vault function it belongs to (rule Z14), `None` for the user's own.
    pub owner: Option<String>,
    /// Whether it is a login; a pass and an entry of an unknown type are for the user's own window
    /// alone (spec 092, FR-024).
    pub login: bool,
}

impl StoredState {
    pub fn view(&self) -> ItemState<'_> {
        ItemState {
            tags: &self.tags,
            in_trash: self.in_trash,
            owner: self.owner.as_deref(),
            login: self.login,
        }
    }
}

/// The state the access rules need of an entry; `None` for a missing entry.
pub fn item_state(q: &mut impl Query, id: &str) -> Result<Option<StoredState>> {
    let Some((owner, kind)) = q.query_row(
        "SELECT owner, kind FROM haex_passwords_item_details WHERE id = ?1",
        params![id],
        |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)),
    )?
    else {
        return Ok(None);
    };
    let in_trash = q
        .query_row(
            "WITH RECURSIVE up(id, parent_id) AS ( \
               SELECT g.id, g.parent_id FROM haex_passwords_group_items gi \
               JOIN haex_passwords_groups g ON g.id = gi.group_id WHERE gi.item_id = ?1 \
               UNION \
               SELECT p.id, p.parent_id FROM haex_passwords_groups p JOIN up ON p.id = up.parent_id) \
             SELECT COUNT(*) FROM up WHERE id = ?2",
            params![id, super::super::TRASH_GROUP_ID],
            |r| r.get::<_, i64>(0),
        )?
        .unwrap_or(0)
        > 0;
    Ok(Some(StoredState {
        tags: tags::names_of_item(q, id)?,
        in_trash,
        owner,
        login: EntryType::parse(&kind).is_login(),
    }))
}

/// The ids of the entries in the trash: those whose folder is the trash or lies below it.
pub fn trashed_item_ids(q: &mut impl Query) -> Result<HashSet<String>> {
    Ok(q.query_map(
        "WITH RECURSIVE trash_groups(id) AS ( \
           SELECT ?1 \
           UNION \
           SELECT g.id FROM haex_passwords_groups g JOIN trash_groups t ON g.parent_id = t.id) \
         SELECT gi.item_id FROM haex_passwords_group_items gi \
         JOIN trash_groups tg ON tg.id = gi.group_id",
        params![super::super::TRASH_GROUP_ID],
        |r| r.get::<_, String>(0),
    )?
    .into_iter()
    .collect())
}

/// The headers a caller from outside may see: entries that are not in the trash and whose tags
/// meet the scope (Z4, Z13). Only logins (spec 092, FR-024): a card or a ticket is no credential,
/// and an entry of a type this build does not know is not offered either.
pub fn headers_in_scope(
    q: &mut impl Query,
    scope: &super::super::access::Scope,
    caller: &Caller,
) -> Result<Vec<ItemHeader>> {
    headers_in_scope_of(q, scope, caller, Kinds::Logins)
}

/// [`headers_in_scope`] for the asked types (spec 092): the reader says it wants passes or both.
pub fn headers_in_scope_of(
    q: &mut impl Query,
    scope: &super::super::access::Scope,
    caller: &Caller,
    kinds: Kinds,
) -> Result<Vec<ItemHeader>> {
    let trashed = trashed_item_ids(q)?;
    Ok(load_headers(q, None)?
        .into_iter()
        .filter(|h| kinds.admits(&h.kind))
        .filter(|h| !trashed.contains(&h.id))
        .filter(|h| sees_owned(caller, h.owner.as_deref()))
        .filter(|h| scope.covers(&h.tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>()))
        .collect())
}

/// What the built-in agent may see of every entry of the asked types that is not in the trash
/// (FR-027): title, tag names, folder name and whether a TOTP exists; for a pass its kind, start and
/// end, never a code.
pub fn agent_headers(q: &mut impl Query, kinds: Kinds) -> Result<Vec<AgentHeader>> {
    let trashed = trashed_item_ids(q)?;
    let folders: HashMap<String, Option<String>> = q
        .query_map("SELECT id, name FROM haex_passwords_groups", &[], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .into_iter()
        .collect();
    Ok(load_headers(q, None)?
        .into_iter()
        .filter(|h| kinds.admits(&h.kind))
        .filter(|h| !trashed.contains(&h.id))
        .filter(|h| h.owner.is_none())
        .map(|h| AgentHeader {
            folder: h
                .group_id
                .as_ref()
                .and_then(|g| folders.get(g).cloned().flatten()),
            tags: h.tags.iter().map(|t| t.name.clone()).collect(),
            has_totp: h.has_totp,
            title: h.title,
            id: h.id,
            kind: h.kind,
            pass_kind: h.pass_kind,
            start_date: h.start_date,
            start_at: h.start_at,
            start_zone: h.start_zone,
            expires_at: h.expires_at,
        })
        .collect())
}
