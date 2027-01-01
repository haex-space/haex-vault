//! What the user does with a page as a whole (spec 133, FR-010, FR-011): adding, renaming, and the
//! trash. haex-brain decides which titles are free and what rests in the trash; here is said why a
//! title is refused.

use brain_core::actor::Actor;
use brain_core::ids::PageId;
use brain_kb::page_state::{rename_page, restore_page, trash_page, trashed_pages};
use brain_kb::{json, pages, Env, KbResult};
use brain_store::db::{Query, Transactions};
use brain_store::wiki_repo::{self, PageKind};
use serde_json::{json, Value};
use tauri::{AppHandle, State};
use uuid::Uuid;

use super::{refused, WikiRefusal};
use crate::brain::preview::with_ports;
use crate::error::Result;
use crate::state::AppState;

#[cfg(test)]
#[path = "page_state_tests.rs"]
mod tests;

/// What a title cannot hold: `[[title#heading|shown]]`.
const LINK_SYNTAX: [char; 4] = ['#', '|', '[', ']'];

/// Why no page can have `title`, whatever the wiki holds.
fn unusable(title: &str) -> Option<WikiRefusal> {
    if title.trim().is_empty() {
        return Some(WikiRefusal::NameMissing);
    }
    title
        .contains(LINK_SYNTAX)
        .then_some(WikiRefusal::TitleNotLinkable)
}

/// Why `title` is not free in `wiki` for `page`, or for a new page.
fn not_free(
    db: &mut impl Query,
    wiki: Uuid,
    title: &str,
    page: Option<PageId>,
) -> KbResult<Option<WikiRefusal>> {
    let title = title.trim();
    let Some(holder) = wiki_repo::find_page(db, wiki, title)?.filter(|id| Some(*id) != page) else {
        return Ok(None);
    };
    let holder = wiki_repo::page(db, holder)?;
    Ok(Some(if holder.trashed {
        WikiRefusal::TitleInTrash
    } else if holder.title == title {
        WikiRefusal::TitleTaken
    } else {
        WikiRefusal::TitleEarlier {
            title: holder.title,
        }
    }))
}

/// Adds a page; a wiki that has no page yet is created with its expert.
pub(super) fn add_page(db: &impl Transactions, wiki: &str, title: &str) -> KbResult<Value> {
    if wiki.trim().is_empty() {
        return Ok(refused(&WikiRefusal::NameMissing));
    }
    if let Some(refusal) = unusable(title) {
        return Ok(refused(&refusal));
    }
    db.write(|tx| {
        if let Some(expert) = wiki_repo::find_expert(tx, wiki.trim())? {
            if let Some(refusal) = not_free(tx, expert.wiki_id, title, None)? {
                return Ok(refused(&refusal));
            }
        }
        let page = pages::add_page(tx, &Actor::User, wiki, title, PageKind::Concept)?;
        Ok(json!({ "page": json::page_json(&page) }))
    })
}

/// Gives a page another title; the ones it had keep leading to it.
fn rename(db: &impl Transactions, env: &Env<'_>, id: PageId, title: &str) -> KbResult<Value> {
    if let Some(refusal) = unusable(title) {
        return Ok(refused(&refusal));
    }
    db.write(|tx| {
        let page = wiki_repo::page(tx, id)?;
        if page.trashed {
            return Ok(refused(&WikiRefusal::PageInTrash));
        }
        if let Some(refusal) = not_free(tx, page.wiki_id, title, Some(id))? {
            return Ok(refused(&refusal));
        }
        let page = rename_page(tx, env, &Actor::User, id, title)?;
        Ok(json!({ "page": json::page_json(&page) }))
    })
}

/// Moves a page to the trash or takes it out of it. When only the upkeep that follows fails, the
/// page was moved, and the next upkeep makes up for it.
fn set_trashed(
    db: &impl Transactions,
    env: &Env<'_>,
    id: PageId,
    trashed: bool,
) -> KbResult<Value> {
    let moved = if trashed {
        trash_page(db, env, &Actor::User, id)?
    } else {
        restore_page(db, env, &Actor::User, id)?
    };
    if let Some(reason) = &moved.upkeep_failed {
        log::warn!("knowledge base: upkeep after a page was moved failed: {reason}");
    }
    Ok(json::page_json(&moved.page))
}

/// The pages in the trash, the latest first, each with the name of its wiki.
fn trash(db: &impl Transactions) -> KbResult<Value> {
    db.read(|r| {
        let experts = wiki_repo::experts(r)?;
        let pages = trashed_pages(r, &Actor::User)?;
        Ok(pages
            .iter()
            .map(|trashed| {
                let wiki = experts
                    .iter()
                    .find(|expert| expert.wiki_id == trashed.page.wiki_id)
                    .map(|expert| expert.name.as_str());
                json!({
                    "page": json::page_json(&trashed.page),
                    "wiki": wiki,
                    "at": json::time(trashed.at),
                })
            })
            .collect())
    })
}

/// Answers `{ page }` or `{ refused }` ([`WikiRefusal`]).
#[tauri::command]
pub async fn brain_wiki_add_page(
    app: AppHandle,
    state: State<'_, AppState>,
    wiki: String,
    title: String,
) -> Result<Value> {
    with_ports(&app, &state, move |db, _| add_page(db, &wiki, &title)).await
}

/// Answers `{ page }` or `{ refused }` ([`WikiRefusal`]).
#[tauri::command]
pub async fn brain_wiki_rename_page(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    title: String,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        rename(db, env, PageId::from_uuid(id), &title)
    })
    .await
}

/// Moves a page to the trash (`trashed`) or restores it; answers the page.
#[tauri::command]
pub async fn brain_wiki_set_trashed(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    trashed: bool,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        set_trashed(db, env, PageId::from_uuid(id), trashed)
    })
    .await
}

/// The pages in the trash as `[{ page, wiki, at }]`.
#[tauri::command]
pub async fn brain_wiki_trash(app: AppHandle, state: State<'_, AppState>) -> Result<Value> {
    with_ports(&app, &state, |db, _| trash(db)).await
}
