//! How pages and search results read to the model: who wrote a page, a page with its pointers and the result of a search.

use super::super::links::LinkMap;
use super::super::search::{search, SearchPage};
use super::super::store::Page;
use super::super::toc::{iso_date, NOTICE};
use super::super::AuthorKind;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn now() -> i64 {
    crate::passwords::clock::unix_millis(std::time::SystemTime::now())
}

/// Who wrote a page as the model reads it.
pub(super) fn by(kind: &str, name: &str) -> String {
    if AuthorKind::parse(kind) == Some(AuthorKind::User) {
        "the user".to_owned()
    } else {
        name.to_owned()
    }
}

/// A page as `memory_open` gives it to the model, with its pointers out and in.
pub(crate) fn opened(
    page: &Page,
    also: Option<&Page>,
    pages: &[Page],
    devices: &HashMap<String, String>,
) -> Value {
    let links = LinkMap::build(pages.iter().map(|p| (p.title.as_str(), p.body.as_str())));
    let device = |id: &str| {
        devices
            .get(id)
            .cloned()
            .unwrap_or_else(|| "an unknown device".to_owned())
    };
    let mut shown = json!({
        "title": page.title,
        "description": page.description,
        "text": page.body,
        "by": by(&page.author_kind, &page.author_name),
        "device": device(&page.author_device),
        "at": iso_date(page.created_at),
    });
    if let Some(at) = page.changed_at {
        shown["changedBy"] = json!(by(
            page.changed_kind.as_deref().unwrap_or_default(),
            page.changed_name.as_deref().unwrap_or_default()
        ));
        shown["changedAt"] = json!(iso_date(at));
    }
    let points_to: Vec<Value> = links
        .points_to(&page.title)
        .into_iter()
        .map(|pointer| {
            if pointer.missing {
                json!({ "title": pointer.title, "missing": true })
            } else {
                json!(pointer.title)
            }
        })
        .collect();
    let mut result = json!({
        "notice": NOTICE,
        "page": shown,
        "pointsTo": points_to,
        "pointedFrom": links.pointed_from(&page.title),
    });
    if let Some(also) = also {
        result["alsoTitled"] = json!({
            "description": also.description,
            "by": by(&also.author_kind, &also.author_name),
            "at": iso_date(also.created_at),
        });
    }
    result
}

/// What `memory_search` gives the model for `query` over `pages`.
pub(crate) fn search_result(pages: &[Page], query: &str) -> Value {
    let searchable: Vec<SearchPage<'_>> = pages
        .iter()
        .map(|p| SearchPage {
            id: &p.id,
            title: &p.title,
            description: &p.description,
            body: &p.body,
            changed_at: p.last_change(),
        })
        .collect();
    let by_id: HashMap<&str, &Page> = pages.iter().map(|page| (page.id.as_str(), page)).collect();
    let results: Vec<Value> = search(&searchable, query)
        .into_iter()
        .filter_map(|hit| {
            let page = by_id.get(hit.id.as_str())?;
            Some(json!({
                "title": hit.title,
                "description": hit.description,
                "excerpt": hit.excerpt,
                "by": by(&page.author_kind, &page.author_name),
                "at": iso_date(page.created_at),
            }))
        })
        .collect();
    json!({ "notice": NOTICE, "results": results })
}
