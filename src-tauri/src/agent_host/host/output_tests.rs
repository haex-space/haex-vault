//! Large outputs fetched whole (T046, contracts/protocol.md, "Outputs" and rules 7, 8 and 11): a
//! small output inline, a larger one as an HXCF file uploaded when it is first fetched, reused for
//! 24 hours after its first upload attempt and then deleted.

use serde_json::{json, Value};

use crate::agent_host::host::commands::Received;
use crate::agent_host::host::hxcf::{self, FileKey};
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::{
    FILE_LIFETIME_MS, MAX_EVENT_BYTES, MAX_SEALED_BYTES, OUTPUT_INLINE_BYTES, OUTPUT_MAX_BYTES,
    STEP_TEXT_BYTES,
};
use crate::agent_host::testing::controller_rig::open_output;
use crate::agent_host::testing::fake_agent::{big_text, Script};
use crate::agent_host::testing::harness::HostHarness;

/// A host whose one session printed a tool result of `bytes` bytes; the session and the step's
/// output id.
async fn with_output(bytes: usize) -> (HostHarness, String, String) {
    let script = Script::new()
        .tool_result("read_file", big_text(bytes))
        .finish();
    let host = HostHarness::new([script], 2, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("the agent ends");
    let step = host
        .store
        .events_after(&id, 0, u32::MAX)
        .expect("events")
        .into_iter()
        .find(|e| e.kind == "step")
        .expect("the step");
    let output = step.body["outputId"]
        .as_str()
        .expect("an output id")
        .to_owned();
    (host, id, output)
}

/// What the agent printed, as the host stored it.
fn whole(bytes: usize) -> Vec<u8> {
    format!("read_file: {}", big_text(bytes)).into_bytes()
}

/// Sends `output` as controller `index`; its nonce and what the intake did.
fn fetch(host: &HostHarness, index: usize, id: &str, output: &str) -> (String, Received) {
    let envelope = host.command(MessageType::Output, Some(id), json!({ "outputId": output }));
    let received = host.send_from(index, &envelope);
    (envelope.nonce, received)
}

/// The results sealed to controller `index` about the command with `nonce`.
fn results_of(host: &HostHarness, index: usize, nonce: &str) -> Vec<Value> {
    host.results_for(index)
        .into_iter()
        .map(|e| e.body)
        .filter(|body| body["of"] == nonce)
        .collect()
}

/// The one result about `nonce`.
fn result_of(host: &HostHarness, index: usize, nonce: &str) -> Value {
    let mut results = results_of(host, index, nonce);
    assert_eq!(results.len(), 1, "exactly one result: {results:?}");
    results.remove(0)
}

/// Raises the host's time to the clock, as its tick does, and runs the deletion.
async fn tick(host: &HostHarness) -> usize {
    host.intake.tick().expect("the tick");
    host.sweep_blobs().await
}

#[tokio::test(start_paused = true)]
async fn a_large_step_result_is_stored_whole_and_fetched_as_one_file() {
    let (host, id, output) = with_output(10 << 20).await;
    let step = &host.store.events_after(&id, 0, u32::MAX).expect("events")[1];
    assert!(step.body["text"].as_str().expect("text").len() <= STEP_TEXT_BYTES);
    assert_eq!(step.body["truncated"], true);

    let (nonce, received) = fetch(&host, 0, &id, &output);
    assert_eq!(received, Received::Deferred);
    assert!(
        results_of(&host, 0, &nonce).is_empty(),
        "no result before the upload ended"
    );
    host.settle().await;

    let result = result_of(&host, 0, &nonce);
    assert_eq!(result["outcome"], "accepted", "{result}");
    assert_eq!(result["data"]["size"], (10 << 20) + "read_file: ".len());
    assert!(result["data"]["bytes"].is_null());
    assert_eq!(open_output(&host, &result["data"]), Some(whole(10 << 20)));
    assert_eq!(host.blob_server.puts().len(), 1);
    assert_eq!(host.log_outcomes("output"), ["accepted"]);
    for row in host
        .store
        .outbox_due(i64::MAX, u32::MAX)
        .expect("the outbox")
    {
        assert!(row.sealed.len() <= MAX_SEALED_BYTES);
    }
    for envelope in host.results_for(0) {
        assert!(envelope.to_bytes().expect("fits").len() <= MAX_EVENT_BYTES);
    }
}

#[tokio::test(start_paused = true)]
async fn a_small_output_comes_inline_and_uploads_nothing() {
    let (host, id, output) = with_output(2 * 1024).await;
    assert!(whole(2 * 1024).len() <= OUTPUT_INLINE_BYTES);

    let (nonce, received) = fetch(&host, 0, &id, &output);
    assert!(matches!(received, Received::Answered { .. }));
    let result = result_of(&host, 0, &nonce);
    assert_eq!(open_output(&host, &result["data"]), Some(whole(2 * 1024)));
    assert!(result["data"]["file"].is_null());
    assert!(host.blob_server.puts().is_empty());
}

#[test]
fn the_writer_gives_the_bytes_of_the_chats_writer() {
    use crate::chat::peer::files::crypto;
    let key = FileKey::generate().expect("a key");
    let chat_key = crypto::FileKey {
        key: key.key,
        nonce_prefix: key.nonce_prefix,
    };
    for size in [0, 1, 1 << 20, (1 << 20) + 1, 3 << 20] {
        let plaintext = big_text(size).into_bytes();
        assert_eq!(
            hxcf::encrypt(&key, &plaintext).expect("encrypts"),
            crypto::encrypt(&chat_key, &plaintext).expect("the chat encrypts"),
            "{size} bytes"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn fetches_during_and_after_the_upload_share_one_file() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.hold_puts();
    let (first, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    let (second, received) = fetch(&host, 1, &id, &output);
    assert_eq!(received, Received::Deferred);
    // A later command is answered while the upload waits.
    let list = host.send_command(0, MessageType::List, None, json!({ "limit": 5 }));
    let Received::Answered {
        result_seq: list_seq,
        ..
    } = list
    else {
        panic!("list is answered at once: {list:?}");
    };
    host.blob_server.release_puts();
    host.settle().await;

    let a = result_of(&host, 0, &first);
    let b = result_of(&host, 1, &second);
    assert_eq!(a["outcome"], "accepted");
    assert_eq!(a["data"], b["data"]);
    assert_eq!(host.blob_server.puts().len(), 1);
    let output_seq = host
        .results_for(0)
        .into_iter()
        .find(|e| e.body["of"] == first.as_str())
        .expect("the output result")
        .seq;
    assert!(
        output_seq > list_seq,
        "the output result follows the later one"
    );

    // Fetched again within the day: the same file at once, no upload.
    let (third, received) = fetch(&host, 0, &id, &output);
    assert!(matches!(received, Received::Answered { .. }));
    assert_eq!(result_of(&host, 0, &third)["data"], a["data"]);
    assert_eq!(host.blob_server.puts().len(), 1);
    assert_eq!(host.log_outcomes("output"), ["accepted"; 3]);
    // What the store keeps of an output result is its outcome, never the file or its key.
    for stored in host
        .store
        .results_after(&host.controllers[0].key, 0, u32::MAX)
        .expect("results")
    {
        if stored.command_type == "output" {
            assert!(stored.body.get("data").is_none(), "{}", stored.body);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_oversized_file_url_refuses_the_fetch_instead_of_storing_an_unrecoverable_result() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.set_url_base(&"x".repeat(13 * 1024));
    let (nonce, received) = fetch(&host, 0, &id, &output);
    assert_eq!(received, Received::Deferred);
    host.settle().await;
    let result = result_of(&host, 0, &nonce);
    assert_eq!(result["outcome"], "refused", "{result}");
    assert_eq!(result["reason"], "blobUnavailable", "{result}");
    assert!(result["data"].is_null(), "{result}");
    assert_eq!(host.log_outcomes("output"), ["refused"]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_upload_refuses_every_waiting_fetch_and_the_retry_makes_the_same_file() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.hold_puts();
    host.blob_server.fail_puts(1);
    let (first, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    let (second, _) = fetch(&host, 1, &id, &output);
    host.blob_server.release_puts();
    host.settle().await;
    for (index, nonce) in [(0, &first), (1, &second)] {
        let result = result_of(&host, index, nonce);
        assert_eq!(result["reason"], "blobUnavailable", "{result}");
    }
    assert_eq!(host.log_outcomes("output"), ["refused", "refused"]);

    let (again, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    let result = result_of(&host, 0, &again);
    assert_eq!(result["outcome"], "accepted");
    assert_eq!(open_output(&host, &result["data"]), Some(whole(20 * 1024)));
    let puts = host.blob_server.puts();
    assert_eq!(puts.len(), 2);
    assert_eq!(puts[0], puts[1], "the retry uploads the same file");
}

#[tokio::test(start_paused = true)]
async fn a_restart_during_the_upload_refuses_the_fetch_and_the_next_fetch_makes_the_same_file() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.hold_puts();
    let (nonce, _) = fetch(&host, 0, &id, &output);
    host.settle().await;

    let host = host.restart([]);
    let result = result_of(&host, 0, &nonce);
    assert_eq!(result["outcome"], "refused");
    assert_eq!(result["reason"], "hostRestarted");
    assert_eq!(host.log_outcomes("output"), ["refused"]);

    let (again, _) = fetch(&host, 0, &id, &output);
    host.blob_server.release_puts();
    host.settle().await;
    let result = result_of(&host, 0, &again);
    assert_eq!(result["outcome"], "accepted", "{result}");
    assert_eq!(open_output(&host, &result["data"]), Some(whole(20 * 1024)));
    let puts = host.blob_server.puts();
    assert_eq!(puts.len(), 2);
    assert_eq!(
        puts[0], puts[1],
        "the upload after the restart makes the same file"
    );
}

#[tokio::test(start_paused = true)]
async fn the_file_is_deleted_a_day_after_its_first_upload_attempt() {
    let (host, id, output) = with_output(20 * 1024).await;
    let (first, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    let url = result_of(&host, 0, &first)["data"]["file"]["url"].clone();
    let sha = host.blob_server.puts()[0].clone();

    host.advance(FILE_LIFETIME_MS - 1).await;
    assert_eq!(tick(&host).await, 0);
    assert!(host
        .blob_server
        .download(url.as_str().expect("a url"))
        .is_some());
    host.advance(1).await;
    assert_eq!(tick(&host).await, 1);
    assert_eq!(host.blob_server.deletes(), std::slice::from_ref(&sha));
    assert_eq!(host.blob_server.stored(), 0);
    assert_eq!(tick(&host).await, 0, "a deleted file is forgotten");

    // The next fetch uploads anew, with a new key.
    let (next, received) = fetch(&host, 0, &id, &output);
    assert_eq!(received, Received::Deferred);
    host.settle().await;
    let result = result_of(&host, 0, &next);
    assert_ne!(result["data"]["file"]["url"], url);
    assert_ne!(host.blob_server.puts()[1], sha);
    assert_eq!(open_output(&host, &result["data"]), Some(whole(20 * 1024)));
}

#[tokio::test(start_paused = true)]
async fn a_failed_delete_is_retried_and_an_upload_that_never_ended_is_deleted_too() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.fail_puts(1);
    fetch(&host, 0, &id, &output);
    host.settle().await;

    host.advance(FILE_LIFETIME_MS).await;
    host.blob_server.fail_deletes(1);
    assert_eq!(tick(&host).await, 0);
    assert_eq!(host.blob_server.deletes().len(), 1);
    assert_eq!(tick(&host).await, 1, "deleted at the next tick");
    assert_eq!(host.blob_server.deletes().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_running_upload_is_not_deleted() {
    let (host, id, output) = with_output(20 * 1024).await;
    host.blob_server.hold_puts();
    let (nonce, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    host.advance(FILE_LIFETIME_MS).await;
    assert_eq!(tick(&host).await, 0);
    assert!(host.blob_server.deletes().is_empty());
    host.blob_server.release_puts();
    host.settle().await;
    assert_eq!(result_of(&host, 0, &nonce)["outcome"], "accepted");
}

#[tokio::test(start_paused = true)]
async fn a_fetch_after_the_day_deletes_the_old_file_first_and_is_refused_when_it_cannot() {
    let (host, id, output) = with_output(20 * 1024).await;
    fetch(&host, 0, &id, &output);
    host.settle().await;
    host.advance(FILE_LIFETIME_MS).await;
    host.intake.tick().expect("the tick");

    host.blob_server.fail_deletes(1);
    let (refused, received) = fetch(&host, 0, &id, &output);
    assert_eq!(received, Received::Deferred);
    host.settle().await;
    assert_eq!(result_of(&host, 0, &refused)["reason"], "blobUnavailable");

    let (next, _) = fetch(&host, 0, &id, &output);
    host.settle().await;
    assert_eq!(result_of(&host, 0, &next)["outcome"], "accepted");
    assert_eq!(host.blob_server.deletes().len(), 2);
    assert_eq!(host.blob_server.stored(), 1, "only the new file is left");
}

#[tokio::test(start_paused = true)]
async fn an_output_over_the_limit_is_stored_cut_and_says_so() {
    let host = HostHarness::new([], 1, 4);
    let id = host.create_session("t");
    let data = vec![b'x'; OUTPUT_MAX_BYTES + 1];
    let meta = host
        .store
        .transaction(|tx| {
            tx.insert_output(&id, "o", "step", &data)?;
            tx.output_meta(&id, "o")
        })
        .expect("stored")
        .expect("found");
    assert_eq!((meta.0, meta.1), (OUTPUT_MAX_BYTES as u64, true));
}
