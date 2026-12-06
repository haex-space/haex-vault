//! Tool-call formats of the llama.cpp engine (spec 070; contract: `contracts/tool-call-formats.md`).
//!
//! A format knows how one model family writes a tool call. It is chosen from the model file's own chat
//! template (`detect`), never from the model's name, so a renamed or re-quantised file keeps working and a
//! template this engine does not know is refused instead of guessed at.

mod gemma4;
mod hermes;
mod holdback;
mod qwen_xml;

use serde_json::{json, Value};

use crate::adapters::types::{ChatMessage, ChatRole, ToolCall, ToolSpec};

pub use gemma4::Gemma4;
pub use hermes::Hermes;
pub use holdback::Holdback;
pub use qwen_xml::QwenXml;

/// What a finished answer turns into.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub reasoning: Option<String>,
    pub content: String,
    pub calls: Vec<ToolCall>,
}

/// The tags a model family wraps its thinking in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thinking {
    pub open: &'static str,
    pub close: &'static str,
}

/// `<think>…</think>`, the Qwen family's tags and the default.
pub const THINK: Thinking = Thinking {
    open: "<think>",
    close: "</think>",
};

/// One way a model family writes tool calls.
pub trait ChatFormat: Sync {
    /// Short name for messages and logs.
    fn name(&self) -> &'static str;

    /// True when `template` (the file's chat template text) carries this format's marks.
    fn fingerprint(&self, template: &str) -> bool;

    /// The string a call block starts with; streamed text is held back from its first character on.
    fn marker(&self) -> &'static str;

    /// Further strings that hold streamed text back like the marker: markup the model may write inside an
    /// answer that `parse` removes again.
    fn stray_markers(&self) -> &'static [&'static str] {
        &[]
    }

    /// Fragments of a call that are leftovers wherever they show up in an answer: a call the model wrote
    /// without its wrapper, or a closing tag with no block. Unlike [`ChatFormat::stray_markers`] they are
    /// not held back or removed: the person sees the lost call as it was written, and a model check reads
    /// the answer for them (spec 113 FR-007).
    fn leak_markers(&self) -> &'static [&'static str] {
        &[]
    }

    /// The tags the family's thinking is wrapped in.
    fn thinking(&self) -> Thinking {
        THINK
    }

    /// Reads the call blocks out of `text`: returns the text without them and the calls, in order.
    fn parse_calls(&self, text: &str, tools: &[ToolSpec]) -> (String, Vec<ToolCall>);

    /// Turns haex-vault's flat history into the messages the template reads. The default fits the Qwen
    /// family; a format whose template reads another shape overrides it.
    fn shape_messages(&self, system_prompt: Option<&str>, history: &[ChatMessage]) -> Vec<Value> {
        default_messages(system_prompt, history)
    }

    /// Splits thinking off, then reads the calls out of what is left.
    fn parse(&self, text: &str, tools: &[ToolSpec]) -> Parsed {
        let (reasoning, text) = split_thinking(text);
        let (content, calls) = self.parse_calls(&text, tools);
        Parsed {
            reasoning,
            content,
            calls,
        }
    }
}

/// The formats this engine knows, in the order `detect` tries them.
static FORMATS: [&dyn ChatFormat; 3] = [&Gemma4, &QwenXml, &Hermes];

/// The format whose marks the template carries, or `None` when the engine does not know the syntax.
pub fn detect(template: &str) -> Option<&'static dyn ChatFormat> {
    FORMATS.iter().copied().find(|f| f.fingerprint(template))
}

/// The version of how this engine reads model output: the formats, their markers and their parsers.
/// Stored model checks (spec 113) hold only for the version they ran under, so bump it with any change
/// to what a format reads or removes from an answer.
///
/// ponytail: a test pins the declared markers, so a changed marker without a bump fails; a parser fix
/// that touches no marker needs a manual bump, which review of a change to this directory catches.
/// Upgrade path: a digest of the recorded outputs of the model-check fixtures instead.
pub const OUTPUT_SUPPORT_VERSION: u32 = 1;

/// What a leftover in an answer is: a tool call that stayed text, or thinking that stayed in the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftoverKind {
    Tool,
    Thinking,
}

/// A marker a format declares, with what its presence in an answer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leftover {
    pub kind: LeftoverKind,
    pub marker: &'static str,
}

/// Every marker the formats declare (call marker, stray and leak markers, thinking tags), once each, in the
/// order of `FORMATS`. A new format brings its markers with its [`ChatFormat`] impl, so there is no second
/// list. A string that is also part of a thinking tag is thinking markup (Gemma 4's `<channel|>`).
pub fn declared_markers() -> Vec<Leftover> {
    let mut out: Vec<Leftover> = Vec::new();
    let mut add = |kind, marker: &'static str| match out.iter_mut().find(|l| l.marker == marker) {
        // Declared twice: thinking wins, and the first place in the order stays.
        Some(known) => {
            if kind == LeftoverKind::Thinking {
                known.kind = LeftoverKind::Thinking;
            }
        }
        None => out.push(Leftover { kind, marker }),
    };
    for format in FORMATS.iter().copied() {
        let Thinking { open, close } = format.thinking();
        add(LeftoverKind::Tool, format.marker());
        for &fragment in format.stray_markers().iter().chain(format.leak_markers()) {
            let kind = if open.contains(fragment) || close.contains(fragment) {
                LeftoverKind::Thinking
            } else {
                LeftoverKind::Tool
            };
            add(kind, fragment);
        }
        add(LeftoverKind::Thinking, open);
        add(LeftoverKind::Thinking, close);
    }
    out
}

/// The declared marker that comes first in `text` (the longer one where two start at the same place), or
/// `None` for an answer without any: what a model check reads an answer for (spec 113 FR-007).
pub fn leftover_markup(text: &str) -> Option<Leftover> {
    declared_markers()
        .into_iter()
        .filter_map(|l| text.find(l.marker).map(|at| (at, l)))
        .min_by_key(|(at, l)| (*at, std::cmp::Reverse(l.marker.len())))
        .map(|(_, l)| l)
}

/// The tool definitions in the shape the templates read (`{"type": "function", "function": {…}}`).
pub fn template_tools(tools: &[ToolSpec]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({"type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.input_schema,
            }})
        })
        .collect()
}

/// The history as the Qwen templates read it: consecutive `ToolCall` rows become one assistant message
/// with `tool_calls` (preserving call IDs and arguments as objects), each `ToolResult` row its own
/// `tool` message.
pub fn default_messages(system_prompt: Option<&str>, history: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(system) = system_prompt {
        out.push(json!({"role": "system", "content": system}));
    }
    let mut i = 0;
    while i < history.len() {
        let message = &history[i];
        match &message.role {
            ChatRole::User => out.push(json!({"role": "user", "content": message.content})),
            ChatRole::Assistant => {
                out.push(json!({"role": "assistant", "content": message.content}))
            }
            ChatRole::ToolCall { .. } => {
                let mut calls = Vec::new();
                while let Some(ChatRole::ToolCall {
                    id, name, input, ..
                }) = history.get(i).map(|m| &m.role)
                {
                    calls.push(json!({
                        "type": "function",
                        "id": id,
                        "function": {"name": name, "arguments": input},
                    }));
                    i += 1;
                }
                out.push(json!({"role": "assistant", "content": "", "tool_calls": calls}));
                continue;
            }
            ChatRole::ToolResult {
                call_id, content, ..
            } => out.push(json!({"role": "tool", "content": content, "tool_call_id": call_id})),
        }
        i += 1;
    }
    out
}

/// Splits `<think>…</think>` off the front: the prompt may have opened the block (`enable_thinking`), so
/// everything before a `</think>` is thinking, without a leading `<think>`.
pub fn split_thinking(text: &str) -> (Option<String>, String) {
    match text.find("</think>") {
        Some(end) => {
            let reasoning = text[..end].trim_start_matches("<think>").trim().to_owned();
            let rest = text[end + "</think>".len()..].trim_start().to_owned();
            ((!reasoning.is_empty()).then_some(reasoning), rest)
        }
        None => (None, text.to_owned()),
    }
}

/// Walks the `<tool_call>…</tool_call>` blocks of `text` and lets `parse_inner` read each block's inside.
/// A block that cannot be read stays in the text exactly as it was written; a block with no closing tag
/// (cut off by the token limit) is read up to its end.
pub(crate) fn scan_tool_calls(
    text: &str,
    parse_inner: impl FnMut(&str) -> Option<(String, Value)>,
) -> (String, Vec<ToolCall>) {
    scan_blocks(text, ("<tool_call>", "</tool_call>"), parse_inner)
}

/// [`scan_tool_calls`] for blocks between any `open` and `close` tags.
pub(crate) fn scan_blocks(
    text: &str,
    (open, close): (&str, &str),
    mut parse_inner: impl FnMut(&str) -> Option<(String, Value)>,
) -> (String, Vec<ToolCall>) {
    let mut content = String::new();
    let mut calls = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        content.push_str(&rest[..start]);
        let after = &rest[start + open.len()..];
        let (inner, next) = match after.find(close) {
            Some(end) => (&after[..end], &after[end + close.len()..]),
            None => (after, ""),
        };
        match parse_inner(inner.trim()) {
            Some((name, input)) => calls.push(ToolCall {
                id: format!("call_{}", calls.len()),
                name,
                input,
            }),
            None => content.push_str(&rest[start..rest.len() - next.len()]),
        }
        rest = next;
    }
    content.push_str(rest);
    (content.trim().to_owned(), calls)
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
