use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use iroh::RelayMode;

use super::*;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::keys::DeviceKeys;
use crate::sync::presence::{day_tag_now, load_all};
use crate::sync::test_support::Member;

#[path = "presence_loop_device_list_checks_tests.rs"]
mod device_list_checks;
#[path = "presence_loop_meetings_tests.rs"]
mod meetings;
#[path = "presence_loop_older_keys_tests.rs"]
mod older_keys;

/// Binds `member`'s endpoint on loopback with no iroh-Relay.
pub(super) async fn bind_loopback(member: &Member) -> SyncNode {
    SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Disabled,
            bind_addr: Some((Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(|_| {}),
    )
    .await
    .expect("bind")
}

/// A meeting `signer` published for `endpoint`, sealed for `day`'s mailbox
/// of `receiver`'s content key.
fn meeting(receiver: &Member, signer: &DeviceKeys, endpoint: [u8; 32], day: u32) -> Event {
    let content_key = crate::storage::query::read(receiver.device.db(), |r| {
        crate::sync::content_keys::current_key(r, &[])
    })
    .expect("read")
    .expect("a content key");
    let (_, mb_pk) = mailbox_keys(&content_key.key, day).expect("mailbox keys");
    let content = PresenceContent::own(
        signer.device_pubkey,
        endpoint,
        None,
        vec![(Ipv4Addr::LOCALHOST, 4000).into()],
        2,
    );
    build(signer, &content, &mb_pk).expect("build")
}

fn problem_of(member: &Member, device: &[u8; 32]) -> Option<crate::sync::problems::Problem> {
    crate::storage::query::read(member.device.db(), |r| crate::sync::problems::of(r, device))
        .expect("read problem")
}

/// A new content key generation for `main`, issued for the list it has now (a device was removed or
/// added since the last one).
fn rotate(main: &Member) -> crate::sync::content_keys::ContentKey {
    let old_key = crate::storage::query::read(main.device.db(), |r| {
        crate::sync::content_keys::current_key(r, &[])
    })
    .expect("read")
    .expect("a content key");
    main.device
        .db()
        .write(|tx| {
            let valid = crate::sync::device_list::valid_lists(
                &crate::sync::device_list::load_all(tx)?,
                &main.vault,
            );
            let effective = crate::sync::device_list::effective(&valid)
                .expect("a list")
                .clone();
            let generation = crate::sync::envelopes::held_keys(tx)?.len() as u64 + 1;
            let key = crate::sync::content_keys::ContentKey::generate(generation);
            crate::sync::content_keys::issue_generation(tx, &key, &effective, &main.keys, 10)
        })
        .expect("issue the next generation");
    old_key
}
