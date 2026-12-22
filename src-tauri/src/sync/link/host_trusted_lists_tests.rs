//! The device lists the main device names before the snapshot are stored with the new list, so a
//! snapshot that left one of them out does not end the link after its last page.
//!
//! On a real vault the snapshot lacked generation 2 of the device lists (its group was refused),
//! generation 3 then had no valid base, and the new list on top of it was "not valid on top of the
//! snapshot": the link failed at 99 %, every time.

use haex_crdt::rusqlite::params;

use super::transfer::{prepare, Joiner};
use super::*;
use crate::storage::query;
use crate::sync::device_list;
use crate::sync::handshake::local_schema;
use crate::sync::link::join::{self, Snapshot};
use crate::sync::link::trust::Trusted;
use crate::sync::test_support::Member;

use super::tests::{effective_devices, newcomer};

/// Runs the end of a link: the main device has lists 1 to 3, the snapshot brought 1 and 3, and the
/// new device finishes with `trusted_lists` as what the `Trust` message named.
async fn finish_without_generation_two(
    trusted_lists: bool,
) -> (
    Member,
    super::tests::Newcomer,
    Result<join::Joined, LinkError>,
) {
    let main = Member::genesis();
    main.issue_list(|list| list);
    main.issue_list(|list| list);
    let joiner = newcomer();
    joiner.device.pull_from(&main.device);
    joiner
        .device
        .db()
        .write(|tx| {
            tx.execute("DELETE FROM device_lists WHERE generation = 2", params![])?;
            Ok(())
        })
        .expect("drop generation 2");
    let held = query::read(joiner.device.db(), |r| device_list::load_all(r)).expect("read lists");
    let mut generations: Vec<i64> = held.iter().map(|list| list.generation).collect();
    generations.sort_unstable();
    assert_eq!(generations, [1, 3], "the snapshot left generation 2 out");

    let code = LinkCode::generate();
    let host = Host {
        replica: &main.device.replica,
        keys: &main.keys,
        vault: main.vault,
        code: &code,
        schema: local_schema(),
        now_ms: 1_000,
    };
    let prepared = prepare(
        &host,
        Joiner {
            device: joiner.keys.device_pubkey,
            endpoint: joiner.keys.endpoint_id,
            vault_device_uuid: joiner.device.db().device_id(),
            name: "new laptop".into(),
        },
        false,
        [7; 32].into(),
    )
    .await
    .expect("prepared");
    let named = query::read(main.device.db(), |r| device_list::load_all(r)).expect("main lists");
    assert_eq!(named.len(), 3, "the main device holds the whole chain");
    let snapshot = Snapshot {
        link_id: prepared.link_id,
        envelopes: prepared.envelopes,
        list_payload: prepared.list_payload,
        list_signature: prepared.list_signature,
        vault_secret: None,
    };
    let (mut sink, _peer) = tokio::io::duplex(1 << 16);
    let result = join::finish(
        &mut sink,
        &joiner.device.replica,
        &joiner.keys,
        1_000,
        snapshot,
        [7; 32].into(),
        main.keys.device_pubkey,
        Trusted {
            vault: main.vault,
            lists: if trusted_lists { named } else { Vec::new() },
        },
    )
    .await;
    (main, joiner, result)
}

#[tokio::test]
async fn a_list_the_snapshot_left_out_comes_from_the_trust_message() {
    let (main, joiner, result) = finish_without_generation_two(true).await;

    result.expect("the link ends with the new device stored");

    let held = query::read(joiner.device.db(), |r| device_list::load_all(r)).expect("read lists");
    let mut generations: Vec<i64> = held.iter().map(|list| list.generation).collect();
    generations.sort_unstable();
    assert_eq!(
        generations,
        [1, 2, 3, 4],
        "the chain is whole, with the new list on top"
    );
    assert!(
        effective_devices(&joiner.device, &main.vault)
            .iter()
            .any(|(device, _)| *device == joiner.keys.device_pubkey),
        "the new device is on the effective list"
    );
}

#[tokio::test]
async fn without_the_trusted_lists_the_missing_generation_ends_the_link() {
    let (_main, joiner, result) = finish_without_generation_two(false).await;

    match result {
        Err(LinkError::List(reason)) => assert!(
            reason.contains("not valid on top of the snapshot"),
            "{reason}"
        ),
        other => panic!("expected the list error, got {other:?}"),
    }
    let held = query::read(joiner.device.db(), |r| device_list::load_all(r)).expect("read lists");
    assert_eq!(
        held.len(),
        2,
        "the failed end stored nothing: the snapshot's two lists remain"
    );
}
