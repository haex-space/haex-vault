use serde_json::Value;

use super::{shorten, NewSession, Origin};
use crate::agent_host::host::session_store::SessionRow;
use crate::agent_host::host::store::StoredEvent;
use crate::agent_host::protocol::limits::{
    BRANCH_MAX_BYTES, MAX_RECOVERY_ITEM_BYTES, STEP_TEXT_BYTES, TITLE_MAX_BYTES,
};
use crate::agent_host::testing::fake_agent::{big_text, Script};
use crate::agent_host::testing::harness::HostHarness;

fn events(host: &HostHarness, id: &str) -> Vec<StoredEvent> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
}

fn row(host: &HostHarness, id: &str) -> SessionRow {
    host.store
        .transaction(|tx| tx.session(id))
        .expect("the store works")
        .expect("the session exists")
}

fn kinds(events: &[StoredEvent]) -> Vec<&str> {
    events.iter().map(|event| event.kind.as_str()).collect()
}

fn new_session(title: &str, branch: Option<&str>) -> NewSession {
    NewSession {
        title: title.to_owned(),
        agent: "fake".to_owned(),
        project: "git:example.org/team/project".to_owned(),
        branch: branch.map(str::to_owned),
        origin: Origin::Host,
        level: 2,
        parent_id: None,
    }
}

#[test]
fn shorten_cuts_at_a_character_boundary() {
    assert_eq!(shorten("abc", 3), ("abc", false));
    assert_eq!(shorten("abcd", 3), ("abc", true));
    // "€" has three bytes: two bytes would cut it, so nothing of it is kept.
    assert_eq!(shorten("a€", 3), ("a", true));
    assert_eq!(shorten("€€", 4), ("€", true));
    assert_eq!(shorten("", 0), ("", false));
}

#[tokio::test(start_paused = true)]
async fn creating_a_session_mints_an_id_and_its_description_as_event_one() {
    let host = HostHarness::new([Script::new().finish()], 1, 4);
    let (id, task) = host.start_session("fix the failing test").await;
    task.await.expect("the task ends");

    assert!(uuid::Uuid::parse_str(&id).is_ok(), "an opaque UUID: {id}");
    let first = &events(&host, &id)[0];
    assert_eq!((first.seq, first.kind.as_str()), (1, "created"));
    let body = &first.body;
    assert_eq!(body["id"], id);
    assert_eq!(body["title"], "fix the failing test");
    assert_eq!(body["agent"], "fake");
    assert_eq!(body["origin"], "host");
    assert_eq!(body["level"], 1);
    assert_eq!(body["state"], "running");
    assert_eq!(body["truncated"], false);
    assert!(body["parentId"].is_null());
    assert!(body["branch"].is_null());
}

#[tokio::test(start_paused = true)]
async fn two_sessions_get_two_ids_and_each_its_own_numbering() {
    let host = HostHarness::new([Script::new().finish(), Script::new().finish()], 1, 4);
    let (a, task_a) = host.start_session("a").await;
    let (b, task_b) = host.start_session("b").await;
    task_a.await.expect("ends");
    task_b.await.expect("ends");

    assert_ne!(a, b);
    for id in [&a, &b] {
        let numbers: Vec<u64> = events(&host, id).iter().map(|e| e.seq).collect();
        assert_eq!(numbers, [1, 2], "created, then the end");
    }
}

#[tokio::test(start_paused = true)]
async fn each_line_of_the_agent_becomes_a_step_in_order() {
    let script = Script::new()
        .text("looking at the failing test")
        .tool_call("read_file", "src/lib.rs")
        .tool_result("read_file", "fn main() {}")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");

    let all = events(&host, &id);
    assert_eq!(kinds(&all), ["created", "step", "step", "step", "state"]);
    let numbers: Vec<u64> = all.iter().map(|e| e.seq).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5], "from 1, without a gap");
    let steps: Vec<(&str, &str)> = all[1..4]
        .iter()
        .map(|e| {
            (
                e.body["kind"].as_str().expect("a kind"),
                e.body["text"].as_str().expect("a text"),
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            ("text", "looking at the failing test"),
            ("toolCall", "read_file: src/lib.rs"),
            ("toolResult", "read_file: fn main() {}"),
        ]
    );
    assert!(all[1..4].iter().all(|e| e.body["truncated"] == false));
}

#[tokio::test(start_paused = true)]
async fn finish_ends_the_session_done() {
    let host = HostHarness::new([Script::new().text("hi").finish()], 1, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");

    let session = row(&host, &id);
    assert_eq!(session.state, "done");
    assert_eq!(session.state_reason, None);
    assert!(session.ended_at.is_some());
    let last = events(&host, &id).pop().expect("an event");
    assert_eq!(last.kind, "state");
    assert_eq!(last.body["state"], "done");
}

#[tokio::test(start_paused = true)]
async fn a_crash_ends_the_session_in_error_with_reason_crashed() {
    for script in [
        Script::new().text("hi").crash(),
        // A script that ends without `finish` is a crash as well.
        Script::new().text("hi"),
    ] {
        let host = HostHarness::new([script], 1, 4);
        let (id, task) = host.start_session("t").await;
        task.await.expect("ends");

        let session = row(&host, &id);
        assert_eq!(session.state, "error");
        assert_eq!(session.state_reason.as_deref(), Some("crashed"));
        let last = events(&host, &id).pop().expect("an event");
        assert_eq!(last.body["state"], "error");
        assert_eq!(last.body["reason"], "crashed");
    }
}

#[tokio::test(start_paused = true)]
async fn a_malformed_line_is_a_raw_step_and_the_session_goes_on() {
    let host = HostHarness::new(
        [Script::new().malformed_line().text("still here").finish()],
        1,
        4,
    );
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");

    let all = events(&host, &id);
    assert_eq!(all[1].body["kind"], "raw");
    assert_eq!(all[2].body["kind"], "text");
    assert_eq!(all[2].body["text"], "still here");
    assert_eq!(row(&host, &id).state, "done");
}

#[tokio::test(start_paused = true)]
async fn title_and_branch_are_cut_at_a_boundary_to_256_bytes_and_marked() {
    let host = HostHarness::new([], 1, 4);
    let title = "€".repeat(200);
    let branch = format!("feature/{}", "é".repeat(200));
    let id = host
        .sessions
        .create(new_session(&title, Some(&branch)))
        .expect("created");

    let body = &events(&host, &id)[0].body;
    let shown_title = body["title"].as_str().expect("a title");
    let shown_branch = body["branch"].as_str().expect("a branch");
    assert!(shown_title.len() <= TITLE_MAX_BYTES);
    assert!(shown_title.len() > TITLE_MAX_BYTES - 3, "as much as fits");
    assert!(title.starts_with(shown_title));
    assert!(shown_branch.len() <= BRANCH_MAX_BYTES);
    assert!(branch.starts_with(shown_branch));
    assert_eq!(body["truncated"], true);
    // The row says the same as the event, so that `list` cannot show more than `created`.
    let session = row(&host, &id);
    assert_eq!(session.title, shown_title);
    assert_eq!(session.branch.as_deref(), Some(shown_branch));
}

#[tokio::test(start_paused = true)]
async fn a_short_title_is_not_marked() {
    let host = HostHarness::new([], 1, 4);
    let id = host
        .sessions
        .create(new_session("short", Some("main")))
        .expect("created");
    let body = &events(&host, &id)[0].body;
    assert_eq!(body["truncated"], false);
    assert_eq!(body["branch"], "main");
}

#[tokio::test(start_paused = true)]
async fn no_event_body_built_from_a_script_is_over_the_recovery_cap() {
    let script = Script::new()
        .text(&big_text(100 * 1024))
        .tool_call("run", &big_text(50 * 1024))
        .tool_result("read_file", big_text(10 << 20))
        .malformed_line()
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, task) = host.start_session(&"t".repeat(5000)).await;
    task.await.expect("ends");

    let all = events(&host, &id);
    assert_eq!(all.len(), 6);
    for event in &all {
        let size = serde_json::to_vec(&serde_json::json!({
            "seq": u64::MAX,
            "type": event.kind,
            "body": event.body,
            "createdAt": i64::MAX,
        }))
        .expect("json")
        .len();
        assert!(
            size <= MAX_RECOVERY_ITEM_BYTES,
            "event {} ({}) is {size} bytes",
            event.seq,
            event.kind
        );
    }
    for step in &all[1..4] {
        let text = step.body["text"].as_str().expect("a text");
        assert!(text.len() <= STEP_TEXT_BYTES);
        assert_eq!(step.body["truncated"], true, "a shortened step says so");
    }
}

#[tokio::test(start_paused = true)]
async fn escaped_step_text_stays_within_the_serialized_recovery_cap() {
    let host = HostHarness::new([], 1, 4);
    let id = host
        .sessions
        .create(new_session("t", None))
        .expect("created");
    host.sessions
        .record_step(
            &id,
            &crate::agent_host::host::agent::Line::Raw("\0".repeat(STEP_TEXT_BYTES)),
        )
        .expect("recorded");

    let step = &events(&host, &id)[1];
    let recovered = serde_json::json!({
        "seq": u64::MAX,
        "type": "step",
        "body": step.body,
        "createdAt": i64::MAX,
    });
    assert!(
        serde_json::to_vec(&recovered).expect("json").len() <= MAX_RECOVERY_ITEM_BYTES,
        "history must fit the item after JSON escaping and wrapper fields"
    );
    assert_eq!(step.body["truncated"], true);
    let output_id = step.body["outputId"].as_str().expect("full text output id");
    assert_eq!(
        host.store
            .transaction(|tx| tx.output_data(&id, output_id))
            .expect("the full step text is stored"),
        vec![0; STEP_TEXT_BYTES]
    );
}

#[tokio::test(start_paused = true)]
async fn a_result_shortened_by_the_agent_is_marked_even_when_its_text_fits() {
    // The line says the whole result had 10 MiB although it carries 12 bytes of it.
    let host = HostHarness::new([Script::new().finish()], 1, 4);
    let id = host
        .sessions
        .create(new_session("t", None))
        .expect("created");
    let line = crate::agent_host::host::agent::Line::ToolResult {
        name: "read_file".to_owned(),
        text: "first bytes".to_owned(),
        bytes: 10 << 20,
    };
    host.sessions.record_step(&id, &line).expect("recorded");

    let step = &events(&host, &id)[1];
    assert_eq!(step.body["truncated"], true);
    assert_eq!(step.body["text"], "read_file: first bytes");
    assert_eq!(step.body["outputId"], Value::Null);
}
