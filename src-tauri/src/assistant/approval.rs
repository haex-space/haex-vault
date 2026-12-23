//! Approvals by voice (spec 066 T081, FR-024): the sentence that asks for one, and what a spoken
//! answer means. haex-vault decides both itself from fixed words; the model is never asked, so it
//! cannot approve its own step.

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::chat::tools::action_tool::ActionTitles;
use crate::chat::tools::ToolOrigin;
use crate::mcp_server::redact::{redact, target_of, SECRET_PLACEHOLDER};

use super::lexicon::{self, lexicon};

/// A yes with more words than this says something else too and is asked again.
const MAX_YES_WORDS: usize = 8;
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

/// Only a short utterance that starts with a yes and holds no refusal, condition or question back
/// counts as consent: "ja, aber nicht an Jonas" is unclear.
pub fn classify(language: &str, text: &str) -> Reply {
    if lexicon::hears("hear.no", language, text) {
        return Reply::No;
    }
    let said = lexicon::words(text);
    let refuses = lexicon()
        .phrases("hear.no", language)
        .iter()
        .any(|no| said.windows(no.len()).any(|window| window == no.as_slice()));
    let clear = lexicon::hears("hear.yes", language, text)
        && said.len() <= MAX_YES_WORDS
        && !refuses
        && !lexicon::hears("hear.doubt", language, text)
        && !text.contains('?');
    if clear {
        Reply::Yes
    } else {
        Reply::Unclear
    }
}

/// What the registry knows about a tool: the titles of an action and the schema that marks its
/// secrets.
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
}

/// The question haex asks: what the step does and to what, whether it is final, and yes or no.
pub fn question(language: &str, request: &Request, facts: &ToolFacts) -> String {
    let mut parts = vec![what(language, request, facts)];
    let (values, complete) = values(&facts.schema, &request.tool_input);
    parts.extend(values);
    if !complete {
        parts.push(lexicon::say("say.approval.more", language, &[]));
    }
    let row = match (request.risk_class.as_str(), request.tool_source.as_str()) {
        // An action is risky only when it is declared destructive; other tools are by default.
        ("risky", "action") => "say.approval.final",
        ("risky", _) => "say.approval.maybeFinal",
        _ => "say.approval",
    };
    // Last, so no value can put a placeholder into the sentence.
    let action = parts.join(", ");
    if crate::agent_memory::gate::is_write_tool(&request.tool_name) {
        return lexicon::say("say.approval.screen", language, &[("action", &action)]);
    }
    lexicon::say(row, language, &[("action", &action)])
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
    let shown = redact(schema, input);
    let mut found = Vec::new();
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
    if text.contains(SECRET_PLACEHOLDER) || Uuid::parse_str(&text).is_ok() {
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
