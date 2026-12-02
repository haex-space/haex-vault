//! `connection_paths` (spec 106, contracts/tauri-commands.md): what it answers from the node's
//! registry and from the join's.

use std::sync::Arc;

use futures::stream;

use super::*;
use crate::sync::connections::{follow, ConnectionPath, Purpose};
use crate::sync::keys;

const REMOTE_A: [u8; 32] = [1; 32];
const REMOTE_B: [u8; 32] = [2; 32];

/// Lists a connection that stays open for the whole test.
async fn open(
    registry: &Arc<ConnectionRegistry>,
    key: usize,
    remote: [u8; 32],
    path: ConnectionPath,
) {
    let registry = Arc::clone(registry);
    tokio::spawn(async move {
        follow(
            &registry,
            key,
            remote,
            Purpose::Sync,
            path,
            stream::pending(),
        )
        .await;
    });
}

async fn settle(registry: &ConnectionRegistry, wanted: usize) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while registry.entries_of(None).len() < wanted {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the registry lists the connections");
}

async fn node_with_two_remotes() -> Arc<ConnectionRegistry> {
    let node = Arc::new(ConnectionRegistry::default());
    open(&node, 1, REMOTE_A, ConnectionPath::Local).await;
    open(&node, 2, REMOTE_B, ConnectionPath::Internet).await;
    settle(&node, 2).await;
    node
}

#[tokio::test]
async fn no_remote_returns_every_entry() {
    let node = node_with_two_remotes().await;
    let found = entries(Some(&node), &ConnectionRegistry::default(), None).expect("entries");
    assert_eq!(found.len(), 2);
}

#[tokio::test]
async fn a_remote_returns_only_its_entries() {
    let node = node_with_two_remotes().await;
    let found = entries(
        Some(&node),
        &ConnectionRegistry::default(),
        Some(&keys::hex(&REMOTE_B)),
    )
    .expect("entries");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].remote_id, keys::hex(&REMOTE_B));
    assert_eq!(found[0].path, ConnectionPath::Internet);
}

#[tokio::test]
async fn an_unknown_remote_returns_an_empty_list() {
    let node = node_with_two_remotes().await;
    let found = entries(
        Some(&node),
        &ConnectionRegistry::default(),
        Some(&keys::hex(&[9; 32])),
    )
    .expect("entries");
    assert!(found.is_empty());
}

#[tokio::test]
async fn while_a_join_runs_and_no_vault_session_exists_the_join_answers() {
    let join = Arc::new(ConnectionRegistry::default());
    open(&join, 1, REMOTE_A, ConnectionPath::Local).await;
    settle(&join, 1).await;

    let found = entries(None, &join, Some(&keys::hex(&REMOTE_A))).expect("entries");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, ConnectionPath::Local);
}

#[test]
fn an_id_that_is_not_hex_is_refused_not_answered_with_nothing() {
    let refused = entries(None, &ConnectionRegistry::default(), Some("not an id"));
    assert!(matches!(refused, Err(HaexError::InvalidInput { .. })));
}
