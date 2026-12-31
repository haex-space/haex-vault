//! The window's commands for the wiki app (spec 133): the wikis with their pages, a page with its
//! text and claims, the search, the tags and properties in use, the versions of a text, and adding, saving and merging. Everything
//! runs as the user and answers with the JSON views of `brain-kb`; parsing, marks and links are
//! decided there. A text or title that is refused is an answer, not an error, so that the editor
//! keeps what was typed and says what is wrong with it.

use brain_core::actor::Actor;
use brain_core::claim::{ClaimStatus, PartialDate, Position};
use brain_core::error::PortError;
use brain_core::ids::{PageId, PageVersionId};
use brain_core::page_text::{MetadataError, PageTextError};
use brain_kb::page_search::{find_pages, search_with_prose, PageFilter};
use brain_kb::read::Query;
use brain_kb::view::claim_view;
use brain_kb::{json, page_text, pages, Env, KbError, KbResult};
use brain_sources::archive::SourcesError;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{self, PageKind, StoredPageVersion};
use brain_store::StoreError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, State};
use ts_rs::TS;
use uuid::Uuid;

use super::preview::{say_in, with_ports};
use super::tools::ops::{self, Op};
use crate::error::Result;
use crate::state::AppState;

#[cfg(test)]
#[path = "wiki_tests.rs"]
mod tests;

/// Why a page, its text or a statement was not stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum WikiRefusal {
    /// A page needs the name of a wiki and a title.
    NameMissing,
    TitleTaken,
    /// The title holds a character that ends or splits a `[[link]]`, so no text could lead to it.
    TitleNotLinkable,
    TooLong,
    RawHtml {
        line: usize,
    },
    NestedProperty {
        key: String,
    },
    DuplicateProperty {
        key: String,
    },
    /// `line` of the text is in the block of properties and holds none.
    NotAProperty {
        line: usize,
    },
    MalformedList {
        key: String,
    },
    /// The block of properties starts and never ends.
    MalformedProperties,
    /// The user has not permitted this source.
    SourceNotPermitted,
    /// The statement was checked but did not become a claim.
    NotIntegrated,
    /// The intake rejected the statement; `check` names the check that failed (`quote`).
    Rejected {
        check: String,
    },
}

impl From<PageTextError> for WikiRefusal {
    fn from(error: PageTextError) -> Self {
        match error {
            PageTextError::TooLong { .. } => Self::TooLong,
            PageTextError::RawHtml { line, .. } => Self::RawHtml { line },
            PageTextError::Metadata(MetadataError::Nested { key }) => Self::NestedProperty { key },
            PageTextError::Metadata(MetadataError::DuplicateKey { key }) => {
                Self::DuplicateProperty { key }
            }
            // Counted from the line after the `---` that is the first line of the text.
            PageTextError::Metadata(MetadataError::NotAKey { line }) => {
                Self::NotAProperty { line: line + 1 }
            }
            PageTextError::Metadata(MetadataError::MalformedList { key }) => {
                Self::MalformedList { key }
            }
            PageTextError::Metadata(MetadataError::Unterminated) => Self::MalformedProperties,
        }
    }
}

fn refused(refusal: &WikiRefusal) -> Value {
    json!({ "refused": refusal })
}

/// Every wiki by the name of its expert, with its pages by title.
fn contents(db: &impl Transactions) -> KbResult<Value> {
    db.read(|r| {
        let mut wikis = Vec::new();
        for expert in wiki_repo::experts(r)? {
            let pages = wiki_repo::pages_of_wiki(r, expert.wiki_id)?;
            wikis.push(json!({
                "id": expert.wiki_id.to_string(),
                "name": expert.name,
                "pages": pages.iter().map(json::page_json).collect::<Vec<_>>(),
            }));
        }
        Ok(Value::Array(wikis))
    })
}

/// The page with its text, the name of its wiki and every claim it holds that passed intake;
/// `None` when there is no such page.
fn page(
    db: &impl Transactions,
    env: &Env<'_>,
    id: PageId,
    language: &str,
) -> KbResult<Option<Value>> {
    let shown = db.read(|r| -> KbResult<Option<Value>> {
        let opened = match page_text::open_page(r, env, &Actor::User, id) {
            Err(KbError::Store(StoreError::NotFound { what: "page", .. })) => return Ok(None),
            opened => opened?,
        };
        let mut shown = json::page_text_json(&opened);
        shown["wiki"] = wiki_repo::experts(r)?
            .into_iter()
            .find(|expert| expert.wiki_id == opened.page.wiki_id)
            .map_or(Value::Null, |expert| Value::from(expert.name));
        let mut claims = Vec::new();
        for claim in pages::page_view(r, &Actor::User, id)?.claims {
            if claim.status != ClaimStatus::Proposed {
                claims.push(json::claim_json(&claim_view(r, env, claim.id)?));
            }
        }
        shown["claims"] = Value::Array(claims);
        Ok(Some(shown))
    })?;
    shown
        .map(|mut shown| {
            say_in(&mut shown, env.vocabulary, language)?;
            Ok(shown)
        })
        .transpose()
}

/// Every tag and every value of a property in all wikis, each with its number of pages.
fn labels(db: &impl Transactions) -> KbResult<Value> {
    db.read(|r| {
        let tags = wiki_repo::tags_in_use(r, None)?;
        let properties = wiki_repo::properties_in_use(r, None)?;
        Ok(json!({
            "tags": tags
                .iter()
                .map(|used| json!({ "tag": used.tag, "pages": used.pages }))
                .collect::<Vec<_>>(),
            "properties": properties
                .iter()
                .map(|used| json!({ "key": used.key, "value": used.value, "pages": used.pages }))
                .collect::<Vec<_>>(),
        }))
    })
}

/// The links between the pages of `wiki`, in the order of the page ids.
fn graph(db: &impl Transactions, wiki: Uuid) -> KbResult<Value> {
    let links = db.read(|r| wiki_repo::graph_edges(r, Some(wiki)))?;
    Ok(links
        .page_edges
        .iter()
        .map(|edge| json!({ "from": edge.from.to_string(), "to": edge.to.to_string() }))
        .collect())
}

/// What the user looks for; at least one of the three.
#[derive(Debug, Default, Deserialize)]
pub struct Wanted {
    /// Words; none when blank.
    #[serde(default)]
    terms: String,
    tag: Option<String>,
    /// The key and one of its values.
    property: Option<(String, String)>,
}

/// Pages that carry the tag and the property and whose title or text holds every word, and apart
/// from them the claims that hold every word, of these pages only when a tag or a property is
/// given. Without words there are no claims.
fn search(
    db: &impl Transactions,
    env: &Env<'_>,
    wanted: &Wanted,
    language: &str,
) -> KbResult<Value> {
    let terms = Some(wanted.terms.as_str()).filter(|terms| !terms.trim().is_empty());
    let carrying = PageFilter {
        tag: wanted.tag.as_deref(),
        property: wanted
            .property
            .as_ref()
            .map(|(key, value)| (key.as_str(), value.as_str())),
        ..PageFilter::default()
    };
    let mut found = db.read(|r| -> KbResult<Value> {
        let pages = find_pages(r, env, &Actor::User, PageFilter { terms, ..carrying })?;
        let mut found = json::pages_json(&pages);
        let mut claims = Vec::new();
        if let Some(terms) = terms {
            let query = Query::Terms(terms.to_owned());
            claims = search_with_prose(r, env, &Actor::User, &query, None)?.claims;
            if carrying.tag.is_some() || carrying.property.is_some() {
                let of: Vec<PageId> = find_pages(r, env, &Actor::User, carrying)?
                    .iter()
                    .map(|found| found.page.id)
                    .collect();
                claims.retain(|claim| of.contains(&claim.page.id));
            }
        }
        found["claims"] = claims.iter().map(json::claim_json).collect();
        Ok(found)
    })?;
    say_in(&mut found, env.vocabulary, language)?;
    Ok(found)
}

/// What a title cannot hold: `[[title#heading|shown]]`.
const LINK_SYNTAX: [char; 4] = ['#', '|', '[', ']'];

/// Adds a page; a wiki that has no page yet is created with its expert.
fn add_page(db: &impl Transactions, wiki: &str, title: &str) -> KbResult<Value> {
    if wiki.trim().is_empty() || title.trim().is_empty() {
        return Ok(refused(&WikiRefusal::NameMissing));
    }
    if title.contains(LINK_SYNTAX) {
        return Ok(refused(&WikiRefusal::TitleNotLinkable));
    }
    db.write(|tx| {
        if let Some(expert) = wiki_repo::find_expert(tx, wiki.trim())? {
            if wiki_repo::find_page(tx, expert.wiki_id, title.trim())?.is_some() {
                return Ok(refused(&WikiRefusal::TitleTaken));
            }
        }
        let page = pages::add_page(tx, &Actor::User, wiki, title, PageKind::Concept)?;
        Ok(json!({ "page": json::page_json(&page) }))
    })
}

/// The stored version, or why the text cannot be one.
fn stored(saved: KbResult<StoredPageVersion>) -> KbResult<Value> {
    match saved {
        Ok(version) => Ok(json!({ "version": json::page_version_json(&version) })),
        Err(KbError::PageText(error)) => Ok(refused(&error.into())),
        Err(error) => Err(error),
    }
}

/// Runs a statement of the user through the intake of haex-brain, without a model. Answers the
/// claim it became or supports with the page that holds it, which is another one when the same
/// statement stands there already, and how many others it contradicts; or why it was refused.
fn propose(db: &impl Transactions, env: &Env<'_>, statement: Value) -> KbResult<Value> {
    let outcome = match ops::run(db, env, &Actor::User, None, true, Op::Propose(statement)) {
        Err(KbError::Sources(SourcesError::Port(PortError::NotPermitted { .. }))) => {
            return Ok(refused(&WikiRefusal::SourceNotPermitted));
        }
        outcome => outcome?,
    };
    if outcome["stage"] == "rejected" {
        let check = outcome["checks"]
            .as_object()
            .and_then(|checks| checks.iter().find(|(_, result)| *result == "failed"))
            .map_or_else(String::new, |(check, _)| check.clone());
        return Ok(refused(&WikiRefusal::Rejected { check }));
    }
    let claim = &outcome["recorded"]["claim"];
    if claim.is_null() {
        log::warn!(
            "knowledge base: a statement was not integrated: {}",
            outcome["not_integrated"]
        );
        return Ok(refused(&WikiRefusal::NotIntegrated));
    }
    Ok(json!({
        "claim": claim,
        "page": outcome["claim"]["page"],
        "disagreements": outcome["claim"]["disagreements"].as_array().map_or(0, Vec::len),
    }))
}

/// What the store holds for a version saved without a note; it takes no empty reason. The
/// history shows no note for it. No word, so it is never taken for a note the user typed.
const NO_NOTE: &str = "-";

/// Saves `text` as the version after `parent`. The note on what changed may be empty.
fn save(
    db: &impl Transactions,
    env: &Env<'_>,
    id: PageId,
    text: &str,
    note: &str,
    parent: Option<PageVersionId>,
) -> KbResult<Value> {
    let reason = match note.trim() {
        "" => NO_NOTE,
        note => note,
    };
    stored(page_text::save_page_text(
        db,
        env,
        &Actor::User,
        id,
        text,
        reason,
        parent,
    ))
}

/// The wikis of the open vault with their pages.
#[tauri::command]
pub async fn brain_wiki_contents(app: AppHandle, state: State<'_, AppState>) -> Result<Value> {
    with_ports(&app, &state, |db, _| contents(db)).await
}

#[tauri::command]
pub async fn brain_wiki_page(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    language: String,
) -> Result<Option<Value>> {
    with_ports(&app, &state, move |db, env| {
        page(db, env, PageId::from_uuid(id), &language)
    })
    .await
}

#[tauri::command]
pub async fn brain_wiki_search(
    app: AppHandle,
    state: State<'_, AppState>,
    wanted: Wanted,
    language: String,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        search(db, env, &wanted, &language)
    })
    .await
}

/// The tags and properties the user can pick pages by.
#[tauri::command]
pub async fn brain_wiki_labels(app: AppHandle, state: State<'_, AppState>) -> Result<Value> {
    with_ports(&app, &state, |db, _| labels(db)).await
}

/// The links between the pages of the wiki `id`, as `[{ from, to }]`.
#[tauri::command]
pub async fn brain_wiki_graph(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
) -> Result<Value> {
    with_ports(&app, &state, move |db, _| graph(db, id)).await
}

/// Every version of a page's text, oldest first.
#[tauri::command]
pub async fn brain_wiki_history(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
) -> Result<Value> {
    with_ports(&app, &state, move |db, _| {
        let versions = Transactions::read(db, |r| {
            page_text::page_history(r, &Actor::User, PageId::from_uuid(id))
        })?;
        Ok(json::page_history_json(&versions))
    })
    .await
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

/// Saves a text as the version after `parent`, the one the editor started from; `reason`
/// may be empty. Answers `{ version }` or `{ refused }` ([`WikiRefusal`]).
#[tauri::command]
pub async fn brain_wiki_save(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    text: String,
    reason: String,
    parent: Option<Uuid>,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        save(
            db,
            env,
            PageId::from_uuid(id),
            &text,
            &reason,
            parent.map(PageVersionId::from_uuid),
        )
    })
    .await
}

/// Saves the text that ends a conflict; `heads` are the versions the user saw. Answers as
/// [`brain_wiki_save`] does.
#[tauri::command]
pub async fn brain_wiki_merge(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    text: String,
    heads: Vec<Uuid>,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        let heads: Vec<PageVersionId> = heads.into_iter().map(PageVersionId::from_uuid).collect();
        stored(page_text::merge_page_text(
            db,
            env,
            &Actor::User,
            PageId::from_uuid(id),
            &text,
            &heads,
        ))
    })
    .await
}

/// A statement of the user with the quote it rests on.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    wiki: String,
    /// The title of the page it goes to.
    page: String,
    #[serde(rename = "type")]
    ty: String,
    text: String,
    source: String,
    quote: String,
    /// The language of the source.
    language: String,
    /// Who says it: free text is no checked fact but somebody's position (haex-brain FR-054).
    holder: String,
    /// The year, month or day it was said; an assessment needs one.
    given_on: Option<PartialDate>,
}

/// Offers `statement` as knowledge: the source is fetched and the quote looked up in it. Answers
/// `{ claim, page, disagreements }` or `{ refused }` ([`WikiRefusal`]).
#[tauri::command]
pub async fn brain_wiki_propose(
    app: AppHandle,
    state: State<'_, AppState>,
    statement: Statement,
) -> Result<Value> {
    with_ports(&app, &state, move |db, env| {
        propose(db, env, proposal(&statement))
    })
    .await
}

/// `statement` as `brain_propose` takes it. The form asks for no frame, so it holds without one.
fn proposal(statement: &Statement) -> Value {
    let position = Position {
        holder: statement.holder.clone(),
        given_on: statement.given_on,
    };
    json!({
        "expert": statement.wiki,
        "page": statement.page,
        "type": statement.ty,
        "free_text": statement.text,
        "frame_independent": true,
        "position": position,
        "quotes": [{
            "source": statement.source,
            "text": statement.quote,
            "language": statement.language,
        }],
    })
}
