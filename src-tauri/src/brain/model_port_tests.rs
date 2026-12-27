//! The turn's model as the model port of the knowledge base (haex-brain T088).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::adapters::types::{AdapterStream, StreamError, ToolCall};
use crate::adapters::{AdapterError, ProviderAdapter, ProviderModel};

type Chunk = Result<StreamChunk, StreamError>;

/// Streams its chunks, then ends, or never ends.
struct Answers {
    chunks: Vec<Chunk>,
    hangs: bool,
    asked: Mutex<Vec<ChatRequest>>,
}

#[async_trait]
impl ProviderAdapter for Answers {
    async fn list_models(&self) -> Result<Vec<ProviderModel>, AdapterError> {
        Ok(Vec::new())
    }

    async fn stream_chat(&self, request: ChatRequest) -> Result<AdapterStream, AdapterError> {
        self.asked.lock().unwrap().push(request);
        let (tx, rx) = unbounded_channel();
        for chunk in self.chunks.clone() {
            tx.send(chunk).expect("the stream is open");
        }
        let hangs = self.hangs;
        let task = tokio::spawn(async move {
            if hangs {
                std::future::pending::<()>().await;
            }
            drop(tx);
        });
        Ok(AdapterStream::new(rx, task.abort_handle()))
    }
}

fn text(content: &str) -> Chunk {
    Ok(StreamChunk::Delta {
        content: content.into(),
        reasoning: Some("thinking".into()),
    })
}

fn done(reason: &str) -> Chunk {
    Ok(StreamChunk::Done {
        finish_reason: Some(reason.into()),
        prompt_tokens: None,
        completion_tokens: None,
        ttft_ms: None,
        total_ms: 0,
    })
}

fn identity() -> ModelIdentity {
    ModelIdentity::new("qwen", "qwen", "f", "").expect("an identity")
}

const REQUEST: ModelRequest = ModelRequest {
    purpose: "read_structure",
    instructions: "Write one statement.",
    data: Vec::new(),
    settings: SETTINGS,
};

async fn ask(
    chunks: Vec<Chunk>,
    hangs: bool,
    cancel: CancellationToken,
) -> (PortResult<ModelAnswer>, Vec<ChatRequest>) {
    let adapter = Arc::new(Answers {
        chunks,
        hangs,
        asked: Mutex::default(),
    });
    let port = TurnModelPort {
        model: TurnModel {
            adapter: adapter.clone(),
            request_model_id: "remote-qwen".into(),
        },
        identity: identity(),
        runtime: Handle::current(),
        cancel,
    };
    let answer = tokio::task::spawn_blocking(move || port.complete(&REQUEST))
        .await
        .expect("no panic");
    let asked = std::mem::take(&mut *adapter.asked.lock().unwrap());
    (answer, asked)
}

#[tokio::test]
async fn the_turns_model_answers_one_request_without_tools() {
    let chunks = vec![text("{\"a\""), text(":1}"), done("stop")];
    let (answer, asked) = ask(chunks, false, CancellationToken::new()).await;
    let answer = answer.expect("an answer");
    assert_eq!(answer.text, "{\"a\":1}", "without what the model thought");
    assert_eq!(answer.identity, identity());
    let [request] = asked.as_slice() else {
        panic!("one request: {asked:?}");
    };
    assert_eq!(request.model_id, "remote-qwen");
    assert_eq!(
        request.system_prompt.as_deref(),
        Some(REQUEST.instructions),
        "the instructions apart from the data"
    );
    assert_eq!(request.messages.len(), 1);
    assert!(request.tools.is_empty());
    assert_eq!(request.sampling, Sampling::Deterministic);
    assert_eq!(request.max_new_tokens, Some(2048));
}

#[tokio::test]
async fn an_answer_that_is_not_whole_is_none() {
    let call = StreamChunk::ToolCalls(vec![ToolCall {
        id: "1".into(),
        name: "brain_decide".into(),
        input: json!({}),
    }]);
    for (chunks, reason) in [
        (vec![text("half"), done("length")], "cut off"),
        (vec![text("half")], "before it was complete"),
        (vec![text("half"), Ok(call), done("tool_use")], "tool"),
        (
            vec![Err(StreamError::Model("the user's request".into()))],
            "rejected the request",
        ),
    ] {
        let (answer, _) = ask(chunks, false, CancellationToken::new()).await;
        let error = answer.expect_err(reason).to_string();
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("the user's request"), "{error}");
    }
}

#[tokio::test]
async fn a_stopped_turn_ends_the_wait() {
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        stop.cancel();
    });
    let (answer, asked) = ask(Vec::new(), true, cancel).await;
    assert_eq!(asked.len(), 1);
    assert!(answer
        .expect_err("stopped")
        .to_string()
        .contains("cancelled"));
}
