use serde_json::json;

use super::{
    declared_markers, default_messages, detect, leftover_markup, scan_tool_calls, split_thinking,
    template_tools, LeftoverKind, OUTPUT_SUPPORT_VERSION,
};
use crate::adapters::types::{ChatMessage, ChatRole, ToolSpec};

const QWEN3: &str = include_str!("../fixtures/qwen3.jinja");
const QWEN3_5: &str = include_str!("../fixtures/qwen3_5.jinja");
const GEMMA4: &str = include_str!("../fixtures/gemma4.jinja");

fn message(role: ChatRole, content: &str) -> ChatMessage {
    ChatMessage {
        role,
        content: content.to_owned(),
        attachments: vec![],
    }
}

fn call(id: &str, name: &str, input: serde_json::Value) -> ChatMessage {
    message(
        ChatRole::ToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            input,
        },
        "",
    )
}

#[test]
fn each_template_picks_its_format() {
    assert_eq!(detect(QWEN3).map(|f| f.name()), Some("hermes-json"));
    assert_eq!(detect(QWEN3_5).map(|f| f.name()), Some("qwen-xml"));
    assert_eq!(detect(GEMMA4).map(|f| f.name()), Some("gemma4"));
}

#[test]
fn a_template_in_a_syntax_the_engine_does_not_know_matches_no_format() {
    assert!(detect("{{ messages }}").is_none());
    assert!(detect("").is_none());
}

#[test]
fn the_xml_mark_wins_over_the_json_mark() {
    // Qwen3.5's template mentions `"arguments"` too; the `<function=` mark decides.
    assert!(QWEN3_5.contains("\"arguments\"") || QWEN3_5.contains("arguments"));
    assert_eq!(detect(QWEN3_5).map(|f| f.name()), Some("qwen-xml"));
}

#[test]
fn thinking_the_prompt_opened_is_split_off() {
    let (reasoning, text) = split_thinking("Let me see.\n</think>\n\nAnswer.");
    assert_eq!(reasoning.as_deref(), Some("Let me see."));
    assert_eq!(text, "Answer.");
}

#[test]
fn an_empty_thinking_block_gives_no_reasoning() {
    assert_eq!(
        split_thinking("<think>\n\n</think>\n\nHi"),
        (None, "Hi".to_owned())
    );
}

#[test]
fn an_answer_without_a_thinking_end_is_all_text() {
    assert_eq!(split_thinking("plain"), (None, "plain".to_owned()));
}

#[test]
fn a_thinking_block_that_opens_in_the_answer_is_split_too() {
    let (reasoning, text) = split_thinking("<think>\nhmm\n</think>\nDone.");
    assert_eq!(reasoning.as_deref(), Some("hmm"));
    assert_eq!(text, "Done.");
}

#[test]
fn history_becomes_messages_with_grouped_tool_calls() {
    let history = [
        message(ChatRole::User, "open sync and list"),
        call("1", "open", json!({"page": "sync"})),
        call("2", "list", json!({})),
        message(
            ChatRole::ToolResult {
                call_id: "1".to_owned(),
                content: "opened".to_owned(),
                is_error: false,
            },
            "",
        ),
        message(ChatRole::Assistant, "Done."),
    ];
    let messages = default_messages(Some("Be brief."), &history);
    assert_eq!(
        messages,
        vec![
            json!({"role": "system", "content": "Be brief."}),
            json!({"role": "user", "content": "open sync and list"}),
            json!({"role": "assistant", "content": "", "tool_calls": [
                {"type": "function", "id": "1", "function": {"name": "open", "arguments": {"page": "sync"}}},
                {"type": "function", "id": "2", "function": {"name": "list", "arguments": {}}},
            ]}),
            json!({"role": "tool", "content": "opened", "tool_call_id": "1"}),
            json!({"role": "assistant", "content": "Done."}),
        ]
    );
}

#[test]
fn tools_take_the_function_shape_templates_read() {
    let tools = [ToolSpec {
        name: "open".to_owned(),
        description: "Opens a page".to_owned(),
        input_schema: json!({"type": "object"}),
    }];
    assert_eq!(
        template_tools(&tools),
        vec![json!({"type": "function", "function": {
            "name": "open", "description": "Opens a page", "parameters": {"type": "object"},
        }})]
    );
}

#[test]
fn scanning_hands_each_block_to_the_reader_and_keeps_what_it_refuses() {
    let (content, calls) = scan_tool_calls(
        "a<tool_call>ok</tool_call>b<tool_call>no</tool_call>c",
        |inner| (inner == "ok").then(|| ("f".to_owned(), json!({}))),
    );
    assert_eq!(calls.len(), 1);
    assert_eq!(content, "ab<tool_call>no</tool_call>c");
}

fn found(text: &str) -> Option<(LeftoverKind, &'static str)> {
    leftover_markup(text).map(|l| (l.kind, l.marker))
}

#[test]
fn a_tool_call_left_as_text_is_found_for_every_format() {
    // Hermes JSON and Qwen XML open a call with the same tag; Gemma 4 has its own.
    assert_eq!(
        found("Sure. <tool_call>{\"name\": \"get_weather\"}</tool_call>"),
        Some((LeftoverKind::Tool, "<tool_call>"))
    );
    assert_eq!(
        found("<|tool_call>call:get_weather{city:<|\"|>Paris<|\"|>}<tool_call|>"),
        Some((LeftoverKind::Tool, "<|tool_call>"))
    );
}

#[test]
fn a_call_written_without_its_wrapper_and_a_lone_closing_tag_are_found() {
    // The Qwen XML body without `<tool_call>`: the parser leaves it in the content, a check reads it.
    for fragment in [
        "<function=get_weather>\n<parameter=city>\nParis\n</parameter>\n</function>",
        "<parameter=city>Paris",
        "Sure.</function>",
        "Sure.</parameter>",
        "Done.\n</tool_call>",
    ] {
        let (kind, _) = found(fragment).unwrap_or_else(|| panic!("{fragment:?} is a leak"));
        assert_eq!(kind, LeftoverKind::Tool, "{fragment:?}");
    }
    assert_eq!(
        found("<function=f>"),
        Some((LeftoverKind::Tool, "<function="))
    );
}

#[test]
fn thinking_left_in_the_answer_is_found_with_the_tags_of_every_family() {
    assert_eq!(
        found("<think>17 + 25"),
        Some((LeftoverKind::Thinking, "<think>"))
    );
    assert_eq!(
        found("42</think>"),
        Some((LeftoverKind::Thinking, "</think>"))
    );
    // The longer mark wins where two start at the same place.
    assert_eq!(
        found("<|channel>thought\nlet me see"),
        Some((LeftoverKind::Thinking, "<|channel>thought"))
    );
    assert_eq!(
        found("42<channel|>"),
        Some((LeftoverKind::Thinking, "<channel|>"))
    );
}

#[test]
fn the_mark_that_comes_first_in_the_text_decides_the_kind() {
    assert_eq!(
        found("<think>hm</think> <tool_call>"),
        Some((LeftoverKind::Thinking, "<think>"))
    );
    assert_eq!(
        found("ok <tool_call> then <think>"),
        Some((LeftoverKind::Tool, "<tool_call>"))
    );
}

#[test]
fn a_clean_answer_has_no_leftover_markup() {
    for text in ["", "42", "It is sunny in Paris, 21 °C.", "a < b and c > d"] {
        assert_eq!(found(text), None, "{text:?}");
    }
}

#[test]
fn a_stray_gemma4_closing_tag_is_leftover_tool_markup() {
    assert_eq!(
        found("<tool_call|>"),
        Some((LeftoverKind::Tool, "<tool_call|>"))
    );
}

#[test]
fn the_declared_markers_are_pinned_to_the_output_support_version() {
    // A marker is how the engine reads every model's output. When this list changes, update it and
    // bump `OUTPUT_SUPPORT_VERSION` in the same change: stored check results of the older output
    // support must stop holding (spec 113 research R5).
    let declared: Vec<(LeftoverKind, &str)> = declared_markers()
        .into_iter()
        .map(|l| (l.kind, l.marker))
        .collect();
    assert_eq!(
        (OUTPUT_SUPPORT_VERSION, declared),
        (
            2,
            vec![
                (LeftoverKind::Tool, "<|tool_call>"),
                (LeftoverKind::Thinking, "<|channel>"),
                (LeftoverKind::Thinking, "<channel|>"),
                (LeftoverKind::Thinking, "<|channel>thought"),
                (LeftoverKind::Tool, "<tool_call>"),
                (LeftoverKind::Tool, "<function="),
                (LeftoverKind::Tool, "<parameter="),
                (LeftoverKind::Tool, "</function>"),
                (LeftoverKind::Tool, "</parameter>"),
                (LeftoverKind::Tool, "</tool_call>"),
                (LeftoverKind::Tool, "<tool_call|>"),
                (LeftoverKind::Thinking, "<think>"),
                (LeftoverKind::Thinking, "</think>"),
            ]
        )
    );
}
