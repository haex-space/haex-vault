use haex_crdt::rusqlite::params;

use super::*;
use crate::sync::test_support::Device;

fn write_thread(device: &Device) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) \
                 VALUES ('t1', 'one', 1, 1)",
                params![],
            )?;
            Ok(())
        })
        .expect("write thread");
}

#[test]
fn the_own_origin_is_raised_to_the_newest_own_cell() {
    let device = Device::new();
    write_thread(&device);
    let own = device.db().device_id();

    let raised = device
        .replica
        .with_own(Vector::new(), false)
        .expect("with own");

    assert!(raised.contains_key(&own), "{raised:?}");
}

#[test]
fn a_bound_on_the_own_origin_is_not_lifted_by_the_newest_own_cell() {
    let device = Device::new();
    write_thread(&device);
    let own = device.db().device_id();

    let kept = device
        .replica
        .with_own(Vector::new(), true)
        .expect("with own");

    assert!(!kept.contains_key(&own), "{kept:?}");
}

#[test]
fn the_own_origin_is_bounded_only_when_the_crate_lowered_it() {
    let device = Device::new();
    let own = device.db().device_id();
    let (newer, older) = ("200/x".to_string(), "100/x".to_string());
    let with = |hlc: &str| Vector::from([(own, hlc.to_string())]);

    assert!(!device
        .replica
        .own_is_bounded(&Vector::new(), &Vector::new()));
    assert!(!device.replica.own_is_bounded(&with(&newer), &with(&newer)));
    assert!(device.replica.own_is_bounded(&with(&newer), &with(&older)));
    assert!(device.replica.own_is_bounded(&with(&newer), &Vector::new()));
}
