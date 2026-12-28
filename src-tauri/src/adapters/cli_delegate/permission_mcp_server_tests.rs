//! The approval call of the bridge process against the listener of the app, over the platform's
//! local transport.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::super::approval_bridge::{bind_socket, start_listener};
use super::super::autonomy::AutonomyMode;
use super::super::DelegateChatContext;
use super::call_approval;
use crate::vault_gate::ChildRegistry;

#[tokio::test]
async fn an_approval_call_reaches_the_listener_and_gets_its_decision() {
    let dir = tempfile::TempDir::new().unwrap();
    let socket = dir.path().join("approval.sock");
    let listener = bind_socket(&socket).expect("the listener binds");
    let context = DelegateChatContext {
        pending_tool_approvals: Arc::new(Mutex::new(HashMap::new())),
        emit: Arc::new(|_: &str, _: serde_json::Value| {}),
        database: None,
        children: ChildRegistry::default(),
        haex: None,
        deny_rules: Vec::new(),
        tools: None,
    };
    // Without a vault the permissive posture denies, so no person has to answer.
    let task = start_listener(
        listener,
        context,
        None,
        AutonomyMode::GatedPermissive,
        dir.path().to_path_buf(),
    );

    let params = json!({"arguments": {"tool_name": "Bash", "input": {"command": "ls"}}});
    let result = call_approval(&socket, Some(&params))
        .await
        .expect("the listener answers");

    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("\"behavior\":\"deny\""));

    // A run that ends, or never starts, takes its listener with it.
    drop(task);
    for _ in 0..500 {
        if call_approval(&socket, Some(&params)).await.is_err() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the listener still answers");
}
