//! A link delivers columns another device wrote and the host signed (spec 118 US4, FR-023,
//! research R12): the new device checks them as attestations and refuses none.

use haex_crdt::rusqlite::params;
use haex_crdt::{column_sig_preimage_from_parts, SignatureProvider};
use serde_json::Value as JsonValue;

use super::tests::{link, threads, write_thread, Newcomer};
use super::*;
use crate::storage::query;
use crate::sync::column_signer::DeviceSigner;
use crate::sync::device_list::{ListedDevice, Role};
use crate::sync::handshake::local_schema;
use crate::sync::test_support::{Device, Member};

/// A new installation whose vault signs and verifies with the app's provider.
fn newcomer_with_the_app_provider() -> Newcomer {
    let device = Device::with_device_signer();
    let installation = device.installation();
    let keys = query::read(device.db(), |r| keys::load_device_keys(r, installation))
        .expect("read keys")
        .expect("device keys");
    Newcomer { device, keys }
}

/// Makes the columns of the thread `id` look as another device wrote them, and signs them as the
/// host does since this change: vouched for, under the HLC of their author.
// The raw connection is the point: a CRDT write would stamp new HLCs and signatures over the ones
// this test plants.
#[allow(clippy::disallowed_methods)]
fn as_written_by_another_device(device: &Device, id: &str, author: uuid::Uuid) {
    let node = format!("{:x}", u128::from_le_bytes(*author.as_bytes()));
    let signer = DeviceSigner::of(device.db())
        .expect("registry lock")
        .expect("the provider of the open vault");
    let row_key = format!(r#"{{"id":"{id}"}}"#);
    device
        .db()
        .with_connection(|conn| {
            let hlcs: String = conn.query_row(
                "SELECT haex_column_hlcs_no_sync FROM chat_threads WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            let hlcs: serde_json::Map<String, JsonValue> =
                serde_json::from_str(&hlcs).expect("column hlcs");
            let (mut new_hlcs, mut sigs) = (serde_json::Map::new(), serde_json::Map::new());
            for (column, hlc) in &hlcs {
                let hlc = hlc.as_str().expect("an hlc");
                let hlc = format!("{}/{node}", hlc.split_once('/').expect("an hlc").0);
                let value: String = conn.query_row(
                    &format!("SELECT json_quote(\"{column}\") FROM chat_threads WHERE id = ?1"),
                    params![id],
                    |r| r.get(0),
                )?;
                let value: JsonValue = serde_json::from_str(&value).expect("a json value");
                let preimage =
                    column_sig_preimage_from_parts("chat_threads", &row_key, column, &hlc, &value);
                let sig = signer.sign_column(&preimage)?;
                assert_eq!(sig[0], 0x02, "the host vouches for {column}");
                sigs.insert(column.clone(), JsonValue::String(keys::hex(&sig)));
                new_hlcs.insert(column.clone(), JsonValue::String(hlc));
            }
            conn.execute(
                "UPDATE chat_threads SET haex_column_hlcs_no_sync = ?1, \
                 haex_column_sigs_no_sync = ?2 WHERE id = ?3",
                params![
                    JsonValue::Object(new_hlcs).to_string(),
                    JsonValue::Object(sigs).to_string(),
                    id
                ],
            )?;
            Ok(())
        })
        .expect("rewrite the columns");
}

#[tokio::test]
async fn columns_another_device_wrote_reach_a_new_device_and_none_is_refused() {
    let main = Member::genesis_on(Device::with_device_signer());
    let author = crate::sync::keys::DeviceKeys::generate();
    let author_uuid = uuid::Uuid::new_v4();
    main.issue_list(|mut list| {
        list.devices.push(ListedDevice {
            device_pubkey: author.device_pubkey,
            endpoint_id: author.endpoint_id,
            role: Role::Linked,
            vault_device_uuid: author_uuid,
            name_sealed: Vec::new(),
            added_at: 2,
        });
        list
    });
    let signer = DeviceSigner::of(main.device.db())
        .expect("registry lock")
        .expect("the host provider");
    query::read(main.device.db(), |r| signer.reload(r)).expect("reload the host's device list");
    write_thread(&main.device, "t1");
    as_written_by_another_device(&main.device, "t1", author_uuid);
    let joiner = newcomer_with_the_app_provider();
    let code = LinkCode::generate();

    let outcome = link(
        &main,
        &joiner,
        &code,
        &code,
        Decision::Accept { as_main: false },
        local_schema(),
    )
    .await;

    outcome.host.expect("the host linked the device");
    outcome.join.expect("the new device joined");
    assert_eq!(
        threads(&joiner.device),
        ["t1"],
        "the columns of the other author arrived"
    );
}
