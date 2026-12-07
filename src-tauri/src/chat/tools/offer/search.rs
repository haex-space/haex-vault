//! The bounded action search: the searchable entries, their scoring and the word matching.

use super::super::action_tool::AgentActionDef;
use super::{words, MAX_SEARCH_RESULTS};
use crate::adapters::types::ToolSpec;
use serde_json::Value;
use std::collections::HashSet;

/// One searchable tool: a built-in action or an extension's tool (spec 018, research R7).
#[derive(Debug, Clone)]
pub struct SearchEntry {
    /// Orders ties: the action id, or the tool name.
    pub key: String,
    pub tool: ToolSpec,
    /// What a query is compared with.
    pub texts: Vec<String>,
}

impl SearchEntry {
    pub fn action(def: &AgentActionDef) -> Self {
        Self {
            key: def.action_id.clone(),
            tool: ToolSpec {
                name: def.tool_name.clone(),
                description: def.description.clone(),
                input_schema: def.input_schema.clone(),
            },
            texts: vec![
                def.action_id.clone(),
                def.tool_name.clone(),
                def.description.clone(),
                def.titles.de.clone(),
                def.titles.en.clone(),
            ],
        }
    }

    /// The search result of this tool, the same form for actions and extension tools.
    pub fn result(&self) -> Value {
        serde_json::json!({
            "tool": self.tool.name,
            "description": self.tool.description,
            "inputSchema": self.tool.input_schema,
        })
    }
}

pub(super) fn search_score(texts: &[String], query: &[String]) -> usize {
    let haystack = texts
        .iter()
        .flat_map(|text| words(text))
        .collect::<HashSet<_>>();
    query
        .iter()
        .filter(|word| haystack.iter().any(|known| word_matches(word, known)))
        .count()
}

/// Shortest word that may match as a prefix, so "extension" finds "extensions" and
/// "Erweiterung" finds "Erweiterungen" without "set" finding "settings".
pub(super) const MIN_PREFIX_LEN: usize = 5;

pub(in super::super) fn word_matches(query: &str, known: &str) -> bool {
    let (shorter, longer) = if query.len() <= known.len() {
        (query, known)
    } else {
        (known, query)
    };
    shorter == longer || (shorter.chars().count() >= MIN_PREFIX_LEN && longer.starts_with(shorter))
}

/// Searches `entries`, with stable key ordering for ties. The cursor is an opaque decimal offset
/// owned by this implementation.
pub fn search_entries<'a>(
    entries: &'a [SearchEntry],
    query: Option<&str>,
    cursor: Option<&str>,
    limit: usize,
) -> (Vec<&'a SearchEntry>, Option<String>) {
    let offset = cursor
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let query = query.map(words);
    let mut ranked: Vec<(usize, &SearchEntry)> = entries
        .iter()
        .filter_map(|entry| {
            let score = query
                .as_ref()
                .map(|query| search_score(&entry.texts, query))
                .unwrap_or(1);
            (score > 0).then_some((score, entry))
        })
        .collect();
    ranked.sort_by(|(left_score, left), (right_score, right)| {
        right_score
            .cmp(left_score)
            .then_with(|| left.key.cmp(&right.key))
    });

    let page_size = limit.clamp(1, MAX_SEARCH_RESULTS);
    let total = ranked.len();
    let page = ranked
        .into_iter()
        .skip(offset)
        .take(page_size)
        .map(|(_, entry)| entry)
        .collect::<Vec<_>>();
    let next = (offset + page.len() < total).then(|| (offset + page.len()).to_string());
    (page, next)
}

/// Searches all registered built-in actions, with stable id ordering for ties.
pub fn search_actions(
    defs: &[AgentActionDef],
    query: Option<&str>,
    cursor: Option<&str>,
    limit: usize,
) -> (Vec<AgentActionDef>, Option<String>) {
    let entries: Vec<SearchEntry> = defs.iter().map(SearchEntry::action).collect();
    let (page, next) = search_entries(&entries, query, cursor, limit);
    let page = page
        .into_iter()
        .filter_map(|entry| defs.iter().find(|def| def.action_id == entry.key).cloned())
        .collect();
    (page, next)
}
