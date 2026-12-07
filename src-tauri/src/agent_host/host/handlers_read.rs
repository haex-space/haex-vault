//! The commands that only read (contracts/protocol.md): `list`, `resultHistory` and `history`.
//! Each answers one bounded page: every item is at most `MAX_RECOVERY_ITEM_BYTES` when it is built,
//! and a page stops before the serialised result would pass `MAX_EVENT_BYTES`. A page always
//! advances: if it holds fewer items than were asked for, the cursor names the last one it holds.

use std::sync::Arc;

use serde_json::{json, Value};

use super::commands::{Call, Handler, Intake, Reply};
use super::session_store::SessionRow;
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{Command, MessageType, Reason};
use crate::agent_host::protocol::limits::{
    MAX_EVENT_BYTES, MAX_PAGE_ITEMS, MAX_RECOVERY_ITEM_BYTES,
};

/// What of `MAX_EVENT_BYTES` the result envelope itself takes besides the page: its fields, the
/// nonce of the command it answers and the names around the items. Generous on purpose.
const RESULT_RESERVE_BYTES: usize = 1024;

/// Registers `list`, `resultHistory` and `history` in the intake.
pub fn register(intake: &mut Intake) {
    intake.register(MessageType::List, Arc::new(ListHandler));
    intake.register(MessageType::ResultHistory, Arc::new(ResultHistoryHandler));
    intake.register(MessageType::History, Arc::new(HistoryHandler));
}

/// The items that fit one page, in order, and whether there are more than were taken.
///
/// An item over `MAX_RECOVERY_ITEM_BYTES`, or one that cannot fit even an empty page, is a broken
/// store: a page that does not advance would be worse than no answer.
fn fit(items: &[Value], asked: usize) -> Result<(Vec<Value>, bool), StoreError> {
    let budget = MAX_EVENT_BYTES - RESULT_RESERVE_BYTES;
    let mut used = 0;
    let mut page = Vec::new();
    for item in items.iter().take(asked) {
        let size = serde_json::to_vec(item)?.len() + 1;
        if size > MAX_RECOVERY_ITEM_BYTES {
            return Err(StoreError::Corrupt("an item is over the recovery cap"));
        }
        if used + size > budget {
            break;
        }
        used += size;
        page.push(item.clone());
    }
    if page.is_empty() && !items.is_empty() {
        return Err(StoreError::Corrupt("an item does not fit an empty page"));
    }
    let more = items.len() > page.len();
    Ok((page, more))
}

struct HistoryHandler;

impl Handler for HistoryHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let (Command::History(body), Some(session)) = (call.command, call.session) else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        if !(1..=MAX_PAGE_ITEMS).contains(&body.limit) {
            return Ok(Reply::Refused(Reason::Malformed));
        }
        if tx.session(session)?.is_none() {
            return Ok(Reply::Refused(Reason::UnknownSession));
        }
        let latest = tx.latest_seq(session)?;
        if body.after > latest {
            return Ok(Reply::Refused(Reason::RangeBeyondLatest));
        }
        let events = tx.events_after(session, body.after, body.limit)?;
        let items: Vec<Value> = events
            .into_iter()
            .map(|event| {
                json!({
                    "seq": event.seq,
                    "type": event.kind,
                    "body": event.body,
                    "createdAt": event.created_at,
                })
            })
            .collect();
        let (page, _) = fit(&items, items.len())?;
        Ok(Reply::Accepted(Some(
            json!({ "events": page, "latest": latest }),
        )))
    }
}

struct ResultHistoryHandler;

impl Handler for ResultHistoryHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let Command::ResultHistory(body) = call.command else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        let asked = body.limit as usize;
        let rows = tx.results_after(&call.sender, body.after, body.limit.saturating_add(1))?;
        let items: Vec<Value> = rows
            .iter()
            .map(|result| {
                json!({
                    "seq": result.seq,
                    "type": result.command_type,
                    "body": result.body,
                    "createdAt": result.created_at,
                })
            })
            .collect();
        let (page, more) = fit(&items, asked)?;
        let next_after = if more {
            page.last().and_then(|item| item.get("seq")).cloned()
        } else {
            None
        };
        Ok(Reply::Accepted(Some(
            json!({ "results": page, "nextAfter": next_after }),
        )))
    }
}

struct ListHandler;

/// The cursor of a session: its place in the order `(created_at, id)`.
fn cursor_of(session: &SessionRow) -> String {
    format!("{}:{}", session.created_at, session.id)
}

fn parse_cursor(cursor: &str) -> Option<(i64, &str)> {
    let (created_at, id) = cursor.split_once(':')?;
    Some((created_at.parse().ok()?, id))
}

impl Handler for ListHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let Command::List(body) = call.command else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        let after = match body.after.as_deref() {
            Some(cursor) => match parse_cursor(cursor) {
                Some(parsed) => Some(parsed),
                None => return Ok(Reply::Refused(Reason::Malformed)),
            },
            None => None,
        };
        let asked = body.limit as usize;
        let rows = tx.sessions_after(after, body.limit.saturating_add(1))?;
        let mut items = Vec::with_capacity(rows.len());
        for row in &rows {
            items.push(json!({
                "id": row.id,
                "title": row.title,
                "agent": row.agent,
                "project": row.project,
                "branch": row.branch,
                "origin": row.origin,
                "level": row.level,
                "state": row.state,
                "stateReason": row.state_reason,
                "parentId": row.parent_id,
                "createdAt": row.created_at,
                "endedAt": row.ended_at,
                "latestSeq": tx.latest_seq(&row.id)?,
            }));
        }
        let (page, more) = fit(&items, asked)?;
        let next_cursor = if more {
            page.len().checked_sub(1).map(|last| cursor_of(&rows[last]))
        } else {
            None
        };
        Ok(Reply::Accepted(Some(
            json!({ "sessions": page, "nextCursor": next_cursor }),
        )))
    }
}
