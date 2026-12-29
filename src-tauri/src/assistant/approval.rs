//! Approvals by voice (spec 066 T081, FR-024): the sentence that asks for one, and what a spoken
//! answer means. haex-vault decides both itself from fixed words; the model is never asked, so it
//! cannot approve its own step.

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use uuid::Uuid;

use crate::chat::tools::action_tool::ActionTitles;
use crate::chat::tools::ToolOrigin;
use crate::mcp_server::redact::{redact, target_of, SECRET_PLACEHOLDER};

use super::lexicon::{self, lexicon};

/// How many input values the question names, and how long each may be.
const MAX_VALUES: usize = 3;
const MAX_VALUE_CHARS: usize = 80;

/// What a spoken answer to an approval means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    /// Neither a clear yes nor a no: haex asks once more, then takes it as a no.
    Unclear,
}

/// Only an utterance that is a yes from its first to its last word counts as consent: "ja, nach dem
/// Essen" and "ja, aber nicht an Jonas" are unclear, whatever the other words mean.
pub fn classify(language: &str, text: &str) -> Reply {
    if lexicon::hears("hear.no", language, text) {
        return Reply::No;
    }
    let said = lexicon::words(text);
    let yes = lexicon().phrases("hear.yes", language);
    let known = [yes, lexicon().phrases("hear.yesExtra", language)].concat();
    let clear = yes
        .iter()
        .any(|phrase| said.starts_with(phrase) && consists_of(&said[phrase.len()..], &known));
    if clear && !text.contains('?') {
        Reply::Yes
    } else {
        Reply::Unclear
    }
}

/// Whether `said` is nothing but `phrases`, one after the other. Phrases may overlap ("i'll take"
/// and "i'll"), so every position is looked at once instead of trying every combination.
pub(super) fn consists_of(said: &[String], phrases: &[Vec<String>]) -> bool {
    let mut reached = vec![false; said.len() + 1];
    reached[0] = true;
    for at in 0..said.len() {
        if reached[at] {
            for phrase in phrases.iter().filter(|p| said[at..].starts_with(p)) {
                reached[at + phrase.len()] = true;
            }
        }
    }
    reached[said.len()]
}

/// What the registry knows about a tool: the titles of an action and the schema that marks its
/// secrets. Without a schema (the tool is gone) no input value is read out.
#[derive(Debug, Clone, Default)]
pub struct ToolFacts {
    pub titles: ActionTitles,
    pub schema: Value,
}

/// The parts of `tool-permission-request` the question needs.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub request_id: Uuid,
    pub tool_name: String,
    #[serde(default)]
    tool_input: Value,
    #[serde(default)]
    risk_class: String,
    #[serde(default)]
    tool_source: String,
    #[serde(default)]
    tool_origin: Option<ToolOrigin>,
    /// A write to the agent memory: the user has to see its whole text (spec 097 FR-021), so only a
    /// window can approve it.
    #[serde(default, rename = "memoryPage", deserialize_with = "is_there")]
    pub needs_window: bool,
}

/// The decisions about the knowledge base whose input names claims and sources by id only: the
/// window shows what they are.
const NAMED_BY_ID: [&str; 3] = ["brain_decide", "brain_rate_source", "brain_keep_full_copy"];

impl Request {
    fn named_by_id(&self) -> bool {
        self.tool_source == "action" && NAMED_BY_ID.contains(&self.tool_name.as_str())
    }

    /// Whether only a window can approve it: the user has to read something there first.
    pub fn wants_window(&self) -> bool {
        self.needs_window || self.named_by_id()
    }
}

/// True for every value, `null` included.
fn is_there<'de, D: Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(value).map(|_| true)
}

/// The question haex asks: what the step does and to what, whether it is final, and yes or no.
pub fn question(language: &str, request: &Request, facts: &ToolFacts) -> String {
    let mut parts = vec![what(language, request, facts)];
    // Ids say nothing when read out.
    if !request.named_by_id() {
        let (values, complete) = values(&facts.schema, &request.tool_input);
        parts.extend(values);
        if !complete {
            parts.push(lexicon::say("say.approval.more", language, &[]));
        }
    }
    let row = match (request.risk_class.as_str(), request.tool_source.as_str()) {
        _ if request.wants_window() => "say.approval.window",
        // An action is risky only when it is declared destructive; other tools are by default.
        ("risky", "action") => "say.approval.final",
        ("risky", _) => "say.approval.maybeFinal",
        _ => "say.approval",
    };
    // Last, so no value can put a placeholder into the sentence.
    lexicon::say(row, language, &[("action", &parts.join(", "))])
}

/// The step in words. Titles exist in German and English; the other languages get the English one.
fn what(language: &str, request: &Request, facts: &ToolFacts) -> String {
    let (de, en) = match &request.tool_origin {
        Some(origin) => (&origin.tool_title_de, &origin.tool_title_en),
        None => (&facts.titles.de, &facts.titles.en),
    };
    let title = if language == "de" { de } else { en };
    let title = [title, en, &request.tool_name]
        .into_iter()
        .find(|title| !title.trim().is_empty())
        .map_or("", |title| title.trim());
    match &request.tool_origin {
        Some(origin) => format!("{}: {title}", origin.extension_name),
        None => title.to_owned(),
    }
}

/// The first few readable input values, the target first, and whether that is all of them.
fn values(schema: &Value, input: &Value) -> (Vec<String>, bool) {
    let mut found = Vec::new();
    if schema.is_null() {
        return (found, false);
    }
    let shown = redact(schema, input);
    let mut complete = true;
    if let Some(target) = target_of(&shown) {
        collect(&Value::String(target), &mut found, &mut complete);
    }
    collect(&shown, &mut found, &mut complete);
    if found.len() > MAX_VALUES {
        found.truncate(MAX_VALUES);
        complete = false;
    }
    (found, complete)
}

/// Texts and numbers of `value`, each once. Ids, secrets, switches and cut texts say nothing when
/// read aloud, so they only leave a hint that there is more.
fn collect(value: &Value, found: &mut Vec<String>, complete: &mut bool) {
    let text = match value {
        Value::Null => return,
        Value::Object(fields) => {
            fields.values().for_each(|v| collect(v, found, complete));
            return;
        }
        Value::Array(items) => {
            items.iter().for_each(|v| collect(v, found, complete));
            return;
        }
        Value::Bool(_) => {
            *complete = false;
            return;
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
    };
    if text.is_empty() {
        return;
    }
    if text.contains(SECRET_PLACEHOLDER) || holds_id(&text) {
        *complete = false;
        return;
    }
    let short: String = text.chars().take(MAX_VALUE_CHARS).collect();
    if short.len() < text.len() {
        *complete = false;
    }
    if !found.contains(&short) {
        found.push(short);
    }
}

/// Whether a UUID stands anywhere in `text`, with or without hyphens: `/entry/<id>` too.
fn holds_id(text: &str) -> bool {
    [36, 32].into_iter().any(|length| {
        text.as_bytes()
            .windows(length)
            .any(|part| Uuid::try_parse_ascii(part).is_ok())
    })
}
