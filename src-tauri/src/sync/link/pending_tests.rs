use super::*;
use crate::storage::query;
use crate::sync::test_support::Device;

fn record(tag: u8, state: State, created_at: i64) -> Pending {
    Pending {
        link_id: [tag; 32],
        peer_device: [tag; 32],
        list_hash: [tag; 32],
        list_payload: vec![tag],
        list_signature: [tag; 64],
        as_main: false,
        resume_secret: [tag; 32].into(),
        state,
        created_at,
        peer_name: Some(format!("device {tag}")),
        plan_total: None,
        plan_done: None,
    }
}

fn put(device: &Device, pending: &Pending) {
    device
        .db()
        .write(|tx| store(tx, pending))
        .expect("store the record");
}

fn paused(device: &Device, now_ms: i64) -> Vec<Pending> {
    query::read(device.db(), |r| load_paused(r, now_ms)).expect("read paused")
}

#[test]
fn a_stored_record_keeps_the_name_the_new_device_gave_itself() {
    let device = Device::new();
    put(&device, &record(1, State::Transferring, 10));

    let all = query::read(device.db(), |r| load_all(r)).expect("read");

    assert_eq!(all.len(), 1);
    assert_eq!(all[0].peer_name.as_deref(), Some("device 1"));
}

#[test]
fn a_record_without_a_name_reads_back_without_one() {
    let device = Device::new();
    let mut anonymous = record(1, State::Transferring, 10);
    anonymous.peer_name = None;
    put(&device, &anonymous);

    let all = query::read(device.db(), |r| load_all(r)).expect("read");

    assert_eq!(all[0].peer_name, None);
}

#[test]
fn only_transferring_records_younger_than_a_day_are_paused() {
    let device = Device::new();
    let now = 10 * MAX_AGE_MS;
    put(&device, &record(1, State::Transferring, now - 1_000));
    put(
        &device,
        &record(2, State::Transferring, now - MAX_AGE_MS - 1),
    );
    put(&device, &record(3, State::AwaitingPublication, now - 1_000));
    put(&device, &record(4, State::Completed, now - 1_000));

    let found = paused(&device, now);

    let ids: Vec<u8> = found.iter().map(|p| p.link_id[0]).collect();
    assert_eq!(ids, [1], "the young transferring one only");
}

#[test]
fn a_record_exactly_a_day_old_is_still_paused_and_one_millisecond_more_is_not() {
    let device = Device::new();
    let created = 5_000;
    put(&device, &record(1, State::Transferring, created));

    assert_eq!(paused(&device, created + MAX_AGE_MS).len(), 1);
    assert_eq!(paused(&device, created + MAX_AGE_MS + 1).len(), 0);
}

#[test]
fn the_plan_is_kept_and_returned_with_the_paused_record() {
    let device = Device::new();
    let link = [1u8; 32];
    put(&device, &record(1, State::Transferring, 10));

    device
        .db()
        .write(|tx| {
            set_plan_total(tx, &link, 1_000)?;
            set_plan_done(tx, &link, 400)
        })
        .expect("set the plan");
    let found = paused(&device, 20);

    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].plan_total, found[0].plan_done),
        (Some(1_000), Some(400))
    );
}

#[test]
fn the_progress_of_a_plan_never_goes_back() {
    let device = Device::new();
    let link = [1u8; 32];
    put(&device, &record(1, State::Transferring, 10));

    device
        .db()
        .write(|tx| {
            set_plan_done(tx, &link, 400)?;
            set_plan_done(tx, &link, 100)
        })
        .expect("set");

    assert_eq!(paused(&device, 20)[0].plan_done, Some(400));
}

#[test]
fn a_missing_record_cannot_take_a_plan() {
    let device = Device::new();

    let updated = device
        .db()
        .write(|tx| {
            set_plan_total(tx, &[9; 32], 5)?;
            set_plan_done(tx, &[9; 32], 5)
        })
        .is_err();

    assert!(updated, "planning requires a pending link record");
    assert!(paused(&device, 0).is_empty());
}

#[test]
fn the_debug_form_of_a_record_hides_the_resume_secret() {
    let mut pending = record(1, State::Transferring, 10);
    pending.resume_secret = [0xAB; 32].into();

    let shown = format!("{pending:?}");

    assert!(!shown.contains("171"), "the secret's bytes show: {shown}");
    assert!(shown.contains("resume_secret"));
}
