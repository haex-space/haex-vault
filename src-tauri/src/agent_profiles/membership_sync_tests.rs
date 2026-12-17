//! One profile per external agent and per provider, last write wins (spec 083 PR N, T115, R15):
//! two devices that put one subject into different profiles end on the later write, because the
//! membership is one row per subject and the sync decides that row column by column.

use std::time::Duration;

use uuid::Uuid;

use super::store;
use super::Subject;
use crate::sync::test_support::Device;

/// Long enough that the second write has a later hybrid clock than the first, whichever device it is on.
fn later() {
    std::thread::sleep(Duration::from_millis(30));
}

/// Two devices of one vault that both know the profiles `one` and `two`.
fn devices() -> (Device, Device, Uuid, Uuid) {
    let (a, b) = (Device::new(), Device::new());
    let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
    a.db()
        .write(|tx| {
            store::create_profile(tx, one, "one")?;
            store::create_profile(tx, two, "two")?;
            Ok(())
        })
        .expect("profiles");
    b.pull_from(&a);
    (a, b, one, two)
}

fn put(device: &Device, subject: &Subject, profile: Uuid) {
    let subject = subject.clone();
    device
        .db()
        .write(move |tx| store::set_membership(tx, &subject, profile))
        .expect("membership written");
}

fn read(device: &Device, subject: &Subject) -> store::Memberships {
    let subject = subject.clone();
    crate::storage::query::read(device.db(), move |q| store::memberships(q, &subject))
        .expect("memberships read")
}

fn subjects() -> [Subject; 2] {
    [
        Subject::Agent(Uuid::new_v4()),
        Subject::Provider(Uuid::new_v4()),
    ]
}

#[test]
fn two_devices_that_choose_different_profiles_end_on_the_later_write() {
    for subject in subjects() {
        let (a, b, one, two) = devices();
        put(&a, &subject, one);
        later();
        put(&b, &subject, two);

        a.pull_from(&b);
        b.pull_from(&a);

        for device in [&a, &b] {
            let memberships = read(device, &subject);
            assert_eq!(memberships.profiles, vec![two], "{}", subject.key());
            assert!(!memberships.unreadable, "{}", subject.key());
        }
    }
}

#[test]
fn it_is_the_time_of_the_write_that_decides_and_not_the_device() {
    for subject in subjects() {
        let (a, b, one, two) = devices();
        put(&b, &subject, two);
        later();
        put(&a, &subject, one);
        a.pull_from(&b);
        b.pull_from(&a);

        for device in [&a, &b] {
            assert_eq!(
                read(device, &subject).profiles,
                vec![one],
                "{}",
                subject.key()
            );
        }
    }
}

#[test]
fn a_change_after_the_sync_moves_the_subject_on_both_devices() {
    for subject in subjects() {
        let (a, b, one, two) = devices();
        put(&a, &subject, one);
        b.pull_from(&a);
        later();
        put(&b, &subject, two);
        a.pull_from(&b);

        for device in [&a, &b] {
            assert_eq!(
                read(device, &subject).profiles,
                vec![two],
                "{}",
                subject.key()
            );
        }
    }
}

#[test]
fn choosing_the_current_profile_again_records_a_newer_write() {
    for subject in subjects() {
        let (a, b, one, two) = devices();
        put(&a, &subject, one);
        b.pull_from(&a);

        // B's different choice has not reached A yet. A then explicitly keeps `one`; that newer
        // intent must beat B's older write when the devices meet, even though A's value is unchanged.
        put(&b, &subject, two);
        later();
        put(&a, &subject, one);
        a.pull_from(&b);
        b.pull_from(&a);

        for device in [&a, &b] {
            assert_eq!(
                read(device, &subject).profiles,
                vec![one],
                "{}: the last explicit choice wins",
                subject.key()
            );
        }
    }
}
