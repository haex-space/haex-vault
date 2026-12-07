use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::agent_host::host::store::StoredEvent;
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::{OUTPUT_CHUNK_BYTES, REQUEST_PREVIEW_BYTES};
use crate::agent_host::testing::fake_agent::{big_text, ControlCall, Script};
use crate::agent_host::testing::harness::HostHarness;

fn events(host: &HostHarness, id: &str) -> Vec<StoredEvent> {
    host.store.events_after(id, 0, u32::MAX).expect("events")
}

fn kinds(host: &HostHarness, id: &str) -> Vec<String> {
    events(host, id).into_iter().map(|e| e.kind).collect()
}

fn state(host: &HostHarness, id: &str) -> String {
    host.store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session")
        .state
}

fn answer(host: &HostHarness, from: usize, id: &str, request: &str) -> Value {
    host.send_command(
        from,
        MessageType::Answer,
        Some(id),
        json!({ "requestId": request, "text": "main" }),
    );
    host.last_result(from)
}

/// A session of a fake agent that asks `r1` and then finishes.
async fn asking(controllers: u8) -> (HostHarness, String) {
    let script = Script::new().ask("r1", "Which branch?").finish();
    let host = HostHarness::new([script], controllers, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    (host, id)
}

#[tokio::test(start_paused = true)]
async fn a_question_opens_a_request_and_the_session_waits() {
    let (host, id) = asking(1).await;

    assert_eq!(kinds(&host, &id), ["created", "request", "state"]);
    let request = &events(&host, &id)[1].body;
    assert_eq!(request["requestId"], "r1");
    assert_eq!(request["kind"], "question");
    assert_eq!(request["prompt"], "Which branch?");
    assert_eq!(request["truncated"], false);
    assert!(
        request["outputId"].is_null(),
        "a request that fits has no output"
    );
    assert_eq!(events(&host, &id)[2].body["state"], "waiting");
    assert_eq!(state(&host, &id), "waiting");
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_appended_reaches_the_agent_once_and_the_session_runs_again() {
    let (host, id) = asking(1).await;

    let result = answer(&host, 0, &id, "r1");
    assert_eq!(result["outcome"], "accepted");
    host.settle().await;

    let all = events(&host, &id);
    let kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["created", "request", "state", "answered", "state", "state"],
        "answered, running, and done after the agent finished"
    );
    assert_eq!(all[3].body["requestId"], "r1");
    assert_eq!(all[4].body["state"], "running");
    assert_eq!(all[5].body["state"], "done");
    let calls = host.launcher.agent(0).calls();
    assert_eq!(
        calls,
        [ControlCall::Answer {
            request: "r1".to_owned(),
            text: "main".to_owned()
        }]
    );
    assert_eq!(host.log_outcomes("answer"), ["accepted"]);
}

#[tokio::test(start_paused = true)]
async fn the_first_answer_wins_and_a_second_is_already_answered() {
    let script = Script::new().ask("r1", "Which branch?").pause("p").finish();
    let host = HostHarness::new([script], 2, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;

    assert_eq!(answer(&host, 0, &id, "r1")["outcome"], "accepted");
    let second = answer(&host, 1, &id, "r1");
    assert_eq!(second["outcome"], "refused");
    assert_eq!(second["reason"], "alreadyAnswered");
    host.settle().await;
    let answered = events(&host, &id)
        .into_iter()
        .filter(|e| e.kind == "answered")
        .count();
    assert_eq!(answered, 1);
    assert_eq!(
        host.launcher.agent(0).calls().len(),
        1,
        "the agent got one answer"
    );
}

#[tokio::test(start_paused = true)]
async fn an_answer_to_a_closed_or_unknown_request_is_not_open() {
    let script = Script::new().ask("r1", "Which branch?").pause("p").finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    host.send_command(0, MessageType::Interrupt, Some(&id), json!({}));
    host.settle().await;

    let closed = answer(&host, 0, &id, "r1");
    assert_eq!(closed["reason"], "notOpen");
    let unknown = answer(&host, 0, &id, "r9");
    assert_eq!(unknown["reason"], "notOpen");
}

#[tokio::test(start_paused = true)]
async fn an_answer_naming_the_request_of_another_session_is_not_open() {
    let host = HostHarness::new(
        [
            Script::new().ask("r1", "first?").finish(),
            Script::new().pause("p").finish(),
        ],
        1,
        4,
    );
    let (a, _task_a) = host.start_session("a").await;
    let (b, _task_b) = host.start_session("b").await;
    host.settle().await;

    let result = answer(&host, 0, &b, "r1");
    assert_eq!(result["reason"], "notOpen");
    assert_eq!(state(&host, &a), "waiting", "the request of `a` stays open");
}

#[tokio::test(start_paused = true)]
async fn an_interrupt_closes_the_open_request_and_the_session_runs() {
    let (host, id) = asking(1).await;

    host.send_command(0, MessageType::Interrupt, Some(&id), json!({}));
    let all = events(&host, &id);
    let closed = all.iter().find(|e| e.kind == "closed").expect("closed");
    assert_eq!(
        closed.body,
        json!({ "requestId": "r1", "reason": "interrupted" })
    );
    assert_eq!(all.last().expect("an event").body["state"], "running");
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_session_closes_its_open_requests() {
    let (host, id) = asking(1).await;

    host.send_command(0, MessageType::Stop, Some(&id), json!({}));
    host.settle().await;
    let all = events(&host, &id);
    let closed = all.iter().find(|e| e.kind == "closed").expect("closed");
    assert_eq!(closed.body["reason"], "sessionEnded");
    let last = all.last().expect("an event");
    assert_eq!(
        (last.body["state"].as_str(), last.body["reason"].as_str()),
        (Some("done"), Some("stopped"))
    );
}

/// A session whose agent asks with a 5 KiB prompt and 5 KiB of options.
async fn big_request() -> (HostHarness, String, String, Vec<String>) {
    let prompt = big_text(5 * 1024);
    let options: Vec<String> = (0..5).map(|n| format!("{n}{}", big_text(1023))).collect();
    let script = Script::new()
        .ask_with("r1", "approval", &prompt, &options)
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    (host, id, prompt, options)
}

fn fetch(host: &HostHarness, id: &str, output_id: &str, offset: u64, length: usize) -> Value {
    host.send_command(
        0,
        MessageType::Output,
        Some(id),
        json!({ "outputId": output_id, "offset": offset, "length": length }),
    );
    host.last_result(0)
}

#[tokio::test(start_paused = true)]
async fn a_shortened_request_is_marked_and_names_the_whole_request() {
    let (host, id, prompt, options) = big_request().await;

    let request = &events(&host, &id)[1].body;
    assert_eq!(request["truncated"], true);
    let shown_prompt = request["prompt"].as_str().expect("a prompt");
    assert_eq!(shown_prompt.len(), REQUEST_PREVIEW_BYTES);
    assert!(prompt.starts_with(shown_prompt));
    let shown_options: usize = request["options"]
        .as_array()
        .expect("options")
        .iter()
        .map(|o| o.as_str().expect("an option").len())
        .sum();
    assert_eq!(shown_options, REQUEST_PREVIEW_BYTES);
    let output_id = request["outputId"].as_str().expect("an output id");

    // Fetched in chunks, the output is the whole request.
    let mut bytes = Vec::new();
    loop {
        let result = fetch(
            &host,
            &id,
            output_id,
            bytes.len() as u64,
            OUTPUT_CHUNK_BYTES,
        );
        assert_eq!(result["outcome"], "accepted", "{result}");
        let chunk = STANDARD
            .decode(result["data"]["bytes"].as_str().expect("bytes"))
            .expect("base64");
        let size = result["data"]["size"].as_u64().expect("a size");
        assert!(chunk.len() <= OUTPUT_CHUNK_BYTES);
        bytes.extend(chunk);
        if bytes.len() as u64 >= size {
            break;
        }
    }
    let whole: Value = serde_json::from_slice(&bytes).expect("the request as JSON");
    assert_eq!(
        whole,
        json!({ "requestId": "r1", "kind": "approval", "prompt": prompt, "options": options })
    );
}

#[tokio::test(start_paused = true)]
async fn output_refuses_a_bad_length_and_an_output_the_session_does_not_have() {
    let (host, id, _, _) = big_request().await;
    let output_id = events(&host, &id)[1].body["outputId"]
        .as_str()
        .expect("an output id")
        .to_owned();

    for length in [0, OUTPUT_CHUNK_BYTES + 1] {
        assert_eq!(
            fetch(&host, &id, &output_id, 0, length)["reason"],
            "malformed"
        );
    }
    assert_eq!(fetch(&host, &id, "nothing", 0, 16)["reason"], "malformed");
    // Past the end there is nothing more.
    let past = fetch(&host, &id, &output_id, 1 << 30, 16);
    assert_eq!(past["outcome"], "accepted");
    assert_eq!(past["data"]["bytes"], "");

    // Another session does not have this output.
    let other = host
        .sessions
        .create(crate::agent_host::host::sessions::NewSession {
            title: "other".to_owned(),
            agent: "fake".to_owned(),
            project: "p".to_owned(),
            branch: None,
            origin: crate::agent_host::host::sessions::Origin::Host,
            level: 1,
            parent_id: None,
        })
        .expect("created");
    assert_eq!(
        fetch(&host, &other, &output_id, 0, 16)["reason"],
        "malformed"
    );
}

#[tokio::test(start_paused = true)]
async fn a_request_id_used_twice_in_a_session_is_kept_as_a_raw_step() {
    let script = Script::new()
        .ask("r1", "first?")
        .ask("r1", "again?")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    answer(&host, 0, &id, "r1");
    host.settle().await;

    let raw = events(&host, &id)
        .into_iter()
        .find(|e| e.kind == "step")
        .expect("the second question as a step");
    assert_eq!(raw.body["kind"], "raw");
    assert!(raw.body["text"]
        .as_str()
        .expect("a text")
        .contains("again?"));
}
