//! Only changes signed by a device of the vault apply (spec 118, US3, SC-003): two stores, one
//! pulling from the other.

use haex_crdt::rusqlite::params;
use haex_crdt::SignatureProvider;

use crate::storage::query::{self, Query};
use crate::sync::change::{Page, PAGE_BUDGET};
use crate::sync::device_list::RemovedDevice;
use crate::sync::inbound::{Inbox, Received};
use crate::sync::outbound::serve_pull_with_budget;
use crate::sync::test_support::{Device, Member};
use crate::sync::{column_signer, keys};

fn write_thread(device: &Device, id: &str, title: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?2, 1, 1)",
                params![id, title],
            )
            .map(drop)
        })
        .expect("write thread");
}

fn title(device: &Device, id: &str) -> Option<String> {
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT title FROM chat_threads WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
    })
    .expect("read title")
}

/// The HLC the title of thread `id` was written with on `device`.
fn title_hlc(device: &Device, id: &str) -> String {
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT json_extract(haex_column_hlcs_no_sync, '$.title') FROM chat_threads \
             WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
    })
    .expect("read hlc")
    .expect("a thread")
}

/// Pulls what `to` lacks from `from` as one pull sent by `sender`; `tamper` sees every page
/// before `to` receives it.
fn pull_with(
    to: &Device,
    from: &Device,
    sender: &str,
    mut tamper: impl FnMut(&mut Page),
) -> Vec<Received> {
    let theirs = to.replica.pull_vector().expect("pull vector");
    let mut outbox =
        serve_pull_with_budget(&from.replica, &theirs, PAGE_BUDGET).expect("serve the pull");
    let mut inbox = Inbox::new().from_device(sender.to_owned());
    let mut received = Vec::new();
    while let Some(mut page) = outbox.next_page() {
        tamper(&mut page);
        received.push(inbox.receive(&to.replica, page).expect("receive"));
    }
    received
}

/// `device` as a further device of `main`'s vault, with the keys its bootstrap made; no list
/// names it yet.
fn member_on(device: Device, main: &Member) -> Member {
    let installation = device.installation();
    let keys = device
        .db()
        .write(|tx| keys::ensure_device_keys(tx, installation, 1))
        .expect("keys");
    Member {
        device,
        keys,
        vault: main.vault,
        installation,
    }
}

#[test]
fn a_wrong_or_stripped_signature_is_refused_and_logged_and_the_rest_applies() {
    const SENDER: &str = "device-sending-forged-groups";
    crate::test_log::install();
    let (receiver, sender) = (Device::new(), Device::new());
    for (id, text) in [
        ("first", "1"),
        ("wrong", "2"),
        ("stripped", "3"),
        ("foreign", "4"),
        ("last", "5"),
    ] {
        write_thread(&sender, id, text);
    }
    let other_vault = haex_crdt::TestSigner::new(&uuid::Uuid::new_v4().to_string());
    let (mut forged, mut foreign) = (Vec::new(), Vec::new());
    pull_with(&receiver, &sender, SENDER, |page| {
        for change in &mut page.changes {
            let row = change.row_pks.clone();
            if row.contains("wrong") {
                let last = change.sig.pop().expect("a signature");
                change.sig.push(if last == '0' { '1' } else { '0' });
            } else if row.contains("stripped") {
                change.sig.clear();
            } else if row.contains("foreign") {
                let column = change.to_column().expect("a column");
                let preimage = haex_crdt::column_sig_preimage(&column);
                change.sig = keys::hex(&other_vault.sign_column(&preimage).expect("sign"));
                foreign.push(change.delivery_hlc().to_string());
                continue;
            } else {
                continue;
            }
            forged.push(change.delivery_hlc().to_string());
        }
    });

    assert_eq!(title(&receiver, "first").as_deref(), Some("1"));
    assert_eq!(title(&receiver, "last").as_deref(), Some("5"));
    for id in ["wrong", "stripped", "foreign"] {
        assert_eq!(title(&receiver, id), None, "{id} does not apply");
    }
    let warnings = crate::test_log::at_least(log::Level::Warn);
    let origin = sender.db().device_id();
    forged.dedup();
    assert_eq!(forged.len(), 2, "one group per forged thread: {forged:?}");
    for hlc in forged {
        assert!(
            warnings.contains(&format!(
                "haex-security: sync: refused change group {origin} {hlc} from device {SENDER}"
            )),
            "the refusal of {hlc} is logged"
        );
    }
    // A valid signature of a key no list of this vault names cannot be told from a device whose
    // list has not arrived yet: the group waits for a list that names its key (FR-014).
    foreign.dedup();
    let held = receiver.db().held_groups().expect("held groups");
    assert!(held.iter().any(|group| group.hlc == foreign[0]));
    assert!(!warnings.contains(&foreign[0]));
}

#[test]
fn a_change_of_a_device_no_list_names_waits_until_a_list_names_it() {
    let main = Member::genesis_on(Device::with_device_signer());
    let other = member_on(Device::with_device_signer(), &main);
    write_thread(&other.device, "early", "waits");

    pull_with(
        &main.device,
        &other.device,
        "a device not yet listed",
        |_| {},
    );
    assert_eq!(
        title(&main.device, "early"),
        None,
        "an unknown signer waits"
    );
    assert!(!main.device.db().held_groups().expect("held").is_empty());

    main.add(&other);
    let released = column_signer::refresh(main.device.db()).expect("reload the signers");
    assert_eq!(title(&main.device, "early").as_deref(), Some("waits"));
    assert!(
        released.contains("chat_threads"),
        "the tables of the released groups are reported: {released:?}"
    );
}

#[test]
fn a_removed_device_counts_up_to_its_limit_and_not_after_it() {
    let main = Member::genesis_on(Device::with_device_signer());
    let other = member_on(Device::with_device_signer(), &main);
    main.add(&other);
    column_signer::refresh(main.device.db()).expect("reload the signers");
    write_thread(&other.device, "before", "kept");
    write_thread(&other.device, "after", "refused");
    let limit = title_hlc(&other.device, "before");

    let removed = other.keys.device_pubkey;
    main.issue_list(|mut list| {
        list.devices
            .retain(|device| device.device_pubkey != removed);
        list.removed.push(RemovedDevice {
            device_pubkey: removed,
            vault_device_uuid: other.device.db().device_id(),
            limit_hlc: limit,
            removed_at: 3,
        });
        list
    });
    column_signer::refresh(main.device.db()).expect("reload the signers");

    pull_with(&main.device, &other.device, "a removed device", |_| {});
    assert_eq!(title(&main.device, "before").as_deref(), Some("kept"));
    assert_eq!(title(&main.device, "after"), None);
}
