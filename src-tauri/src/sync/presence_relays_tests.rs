use std::time::Duration;

use nostr_sdk::client::Client;
use nostr_sdk::local_relay::MockRelay;

use super::*;

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_diff_names_what_to_add_and_what_to_remove() {
    let have = urls(&["wss://a.example", "wss://b.example"]);
    let want = urls(&["wss://b.example", "wss://c.example"]);
    let (add, remove) = diff(&have, &want);
    assert_eq!(add, urls(&["wss://c.example"]));
    assert_eq!(remove, urls(&["wss://a.example"]));
}

#[test]
fn the_same_set_in_another_order_changes_nothing() {
    let have = urls(&["wss://a.example", "wss://b.example"]);
    let want = urls(&["wss://b.example", "wss://a.example"]);
    assert_eq!(diff(&have, &want), (Vec::new(), Vec::new()));
}

#[test]
fn a_repeated_entry_is_added_once() {
    let (add, remove) = diff(&[], &urls(&["wss://a.example", "wss://a.example"]));
    assert_eq!(add, urls(&["wss://a.example"]));
    assert!(remove.is_empty());
}

async fn connected(client: &Client) -> Vec<String> {
    let mut found: Vec<String> = client
        .relays()
        .await
        .into_iter()
        .filter(|(_, relay)| relay.status().is_connected())
        .map(|(url, _)| url.to_string().trim_end_matches('/').to_string())
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn a_changed_set_connects_the_new_relay_and_drops_the_old_one() {
    crate::sync::presence::ensure_crypto_provider();
    let first = MockRelay::run().await.expect("first relay");
    let second = MockRelay::run().await.expect("second relay");
    let (first_url, second_url) = (
        first.url().await.to_string(),
        second.url().await.to_string(),
    );
    let client = Client::new();

    apply(
        &client,
        &[],
        std::slice::from_ref(&first_url),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(
        connected(&client).await,
        vec![first_url.trim_end_matches('/').to_string()]
    );

    apply(
        &client,
        std::slice::from_ref(&first_url),
        std::slice::from_ref(&second_url),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(
        connected(&client).await,
        vec![second_url.trim_end_matches('/').to_string()],
        "the relay that left the set must be gone and the new one connected"
    );
}

#[tokio::test]
async fn an_invalid_address_is_skipped_and_the_rest_still_applies() {
    crate::sync::presence::ensure_crypto_provider();
    let relay = MockRelay::run().await.expect("relay");
    let url = relay.url().await.to_string();
    let client = Client::new();
    apply(
        &client,
        &[],
        &["not a url".to_string(), url.clone()],
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(
        connected(&client).await,
        vec![url.trim_end_matches('/').to_string()]
    );
}
