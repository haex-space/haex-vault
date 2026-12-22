//! A provider's error body is read only up to a cap and a short wait (#1336 CHAT-3): a misconfigured
//! `base_url` or a broken proxy can answer an error status with a body that never ends or stalls,
//! and the streaming client has no total timeout to end that read.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::anthropic::AnthropicAdapter;
use super::openai_compatible::OpenAiCompatibleAdapter;
use super::types::ChatRequest;
use super::{AdapterError, ProviderAdapter};

/// Long enough for a bounded read, far shorter than the 30 s the listing requests may take.
const CALL_LIMIT: Duration = Duration::from_secs(10);

/// Answers every connection with a `500` whose chunked body never ends: `endless` keeps sending
/// 1 KiB chunks (slowly, so a read without a cap grows but does not flood the test machine),
/// otherwise one chunk is followed by silence.
async fn serve_error(endless: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut request = [0u8; 8192];
                let _ = socket.read(&mut request).await;
                let head = "HTTP/1.1 500 Internal Server Error\r\ncontent-type: text/plain\r\n\
                            transfer-encoding: chunked\r\n\r\n";
                if socket.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                let chunk = format!("400\r\n{}\r\n", "x".repeat(1024));
                loop {
                    if socket.write_all(chunk.as_bytes()).await.is_err() {
                        return;
                    }
                    if !endless {
                        std::future::pending::<()>().await;
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            });
        }
    });
    format!("http://{address}")
}

fn request() -> ChatRequest {
    ChatRequest {
        sampling: Default::default(),
        model_id: "test".into(),
        thread_id: None,
        system_prompt: None,
        messages: Vec::new(),
        reasoning_requested: false,
        max_new_tokens: None,
        tools: Vec::new(),
        autonomy_mode: Default::default(),
        autonomy_deny: Default::default(),
        reasoning_option: Default::default(),
        capabilities: Default::default(),
    }
}

/// Every request of both HTTP adapters that reads an error body.
async fn every_error_read(base_url: &str) -> Vec<(&'static str, AdapterError)> {
    let anthropic = AnthropicAdapter::new(base_url.to_owned(), "key".into()).unwrap();
    let openai = OpenAiCompatibleAdapter::new(base_url.to_owned(), "key".into()).unwrap();
    let calls: [(&'static str, &dyn ProviderAdapter, bool); 4] = [
        ("anthropic list_models", &anthropic, false),
        ("anthropic stream_chat", &anthropic, true),
        ("openai list_models", &openai, false),
        ("openai stream_chat", &openai, true),
    ];
    // Side by side, so a stalled body costs the test one short wait, not four.
    futures::future::join_all(calls.into_iter().map(|(name, adapter, stream)| async move {
        let call = async {
            if stream {
                adapter.stream_chat(request()).await.err()
            } else {
                adapter.list_models().await.err()
            }
        };
        let error = tokio::time::timeout(CALL_LIMIT, call)
            .await
            .unwrap_or_else(|_| panic!("{name}: the error body was still being read"))
            .unwrap_or_else(|| panic!("{name}: a 500 is an error"));
        (name, error)
    }))
    .await
}

fn assert_carries_the_start_of_the_body(name: &str, error: &AdapterError) {
    match error {
        AdapterError::Status { status: 500, body } => {
            assert!(body.starts_with("xxxx"), "{name}: {body}");
        }
        other => panic!("{name}: {other:?}"),
    }
}

#[tokio::test]
async fn an_error_body_that_never_ends_is_read_only_up_to_the_cap() {
    let base_url = serve_error(true).await;
    for (name, error) in every_error_read(&base_url).await {
        assert_carries_the_start_of_the_body(name, &error);
    }
}

#[tokio::test]
async fn an_error_body_that_stalls_is_given_up_on_after_a_short_wait() {
    let base_url = serve_error(false).await;
    for (name, error) in every_error_read(&base_url).await {
        assert_carries_the_start_of_the_body(name, &error);
    }
}
