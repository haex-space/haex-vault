use super::*;
use crate::storage::query;
use crate::sync::test_support::Device;

fn record() -> ResumeRecord {
    ResumeRecord {
        link_id: [1; 32],
        host_endpoint: [2; 32],
        host_addr: vec![3, 4, 5],
        resume_secret: [6; 32].into(),
        total: 1_000,
        done: 0,
        started_at: 42,
        refusals: 0,
    }
}

fn load_now(device: &Device) -> Option<ResumeRecord> {
    query::read(device.db(), |r| load(r)).expect("read the record")
}

fn put(device: &Device, record: &ResumeRecord) {
    device
        .db()
        .write(|tx| store(tx, record))
        .expect("store the record");
}

#[test]
fn a_stored_record_is_read_back_whole() {
    let device = Device::new();
    put(&device, &record());

    assert_eq!(load_now(&device), Some(record()));
}

#[test]
fn a_vault_without_a_record_has_none() {
    assert_eq!(load_now(&Device::new()), None);
}

#[test]
fn storing_again_replaces_the_one_row() {
    let device = Device::new();
    put(&device, &record());
    let other = ResumeRecord {
        link_id: [9; 32],
        done: 7,
        ..record()
    };

    put(&device, &other);

    assert_eq!(load_now(&device), Some(other), "one row at most");
}

#[test]
fn done_only_ever_grows() {
    let device = Device::new();
    put(&device, &record());

    device
        .db()
        .write(|tx| {
            set_done(tx, 400)?;
            set_done(tx, 100)
        })
        .expect("set");

    assert_eq!(load_now(&device).expect("record").done, 400);
}

#[test]
fn the_total_only_ever_grows() {
    let device = Device::new();
    put(&device, &record());

    device
        .db()
        .write(|tx| {
            set_total(tx, 1_500)?;
            set_total(tx, 900)
        })
        .expect("set");

    assert_eq!(load_now(&device).expect("record").total, 1_500);
}

#[test]
fn refusals_are_counted_and_a_reached_proof_resets_them() {
    let device = Device::new();
    put(&device, &record());

    let counts: Vec<u32> = (0..3)
        .map(|_| device.db().write(count_refusal).expect("count"))
        .collect();
    assert_eq!(counts, [1, 2, 3]);
    assert_eq!(load_now(&device).expect("record").refusals, 3);

    device.db().write(reset_refusals).expect("reset");

    assert_eq!(load_now(&device).expect("record").refusals, 0);
}

#[test]
fn counting_a_refusal_without_a_record_counts_nothing() {
    let device = Device::new();

    let count = device.db().write(count_refusal).expect("count");

    assert_eq!(count, 0);
}

#[test]
fn deleting_leaves_no_record_and_no_secret() {
    let device = Device::new();
    put(&device, &record());

    device.db().write(delete).expect("delete");

    assert_eq!(load_now(&device), None);
}

#[test]
fn the_secret_never_shows_in_debug_output() {
    let text = format!("{:?}", record());

    assert!(!text.contains("[6, 6"), "{text}");
    assert!(!text.contains("0606"), "{text}");
    assert!(text.contains("redacted"), "{text}");
}

#[test]
fn the_chosen_servers_are_read_back_and_an_older_record_has_none() {
    let device = Device::new();
    put(&device, &record());
    let read = || query::read(device.db(), |r| servers(r)).expect("read the servers");
    assert_eq!(read(), None, "a record written without them");

    let chosen = ServerConfig::only(vec!["wss://own.example".into()], Vec::new());
    device
        .db()
        .write(|tx| set_servers(tx, &chosen))
        .expect("store the servers");

    assert_eq!(read(), Some(chosen));
    assert_eq!(
        load_now(&device),
        Some(record()),
        "the record itself is unchanged"
    );
}
