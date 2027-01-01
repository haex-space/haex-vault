//! Admission requests in the consent register (spec 126 T020).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::tests::{count_requests, keep, listed_roles, main_and_linked, request_of};
use super::*;
use crate::consent::{Decided, OpenQuestion};

fn questions(
    member_replica: &Arc<Replica>,
    own: &DeviceKeys,
) -> (Arc<AdmissionQuestions>, Arc<AtomicUsize>) {
    let told = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&told);
    let questions = AdmissionQuestions::new(
        Arc::clone(member_replica),
        own.clone(),
        Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    (questions, told)
}

fn question(device: &[u8; 32]) -> Option<OpenQuestion> {
    consent::register()
        .questions()
        .into_iter()
        .find(|open| open.id == id_of(device))
}

fn wait_for(done: impl Fn() -> bool) {
    let started = std::time::Instant::now();
    while !done() {
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_request_is_a_question_of_the_main_device_until_the_register_decides() {
    let (main, linked) = main_and_linked();
    let (copy, _) = linked.copy_of();
    keep(&main, &request_of(&copy, "Zweitrechner", 100));
    let (questions, told) = questions(&main.device.replica, &main.keys);
    let device = copy.keys.device_pubkey;

    questions.reconcile();
    questions.reconcile();
    assert!(question(&device).is_some());

    assert_eq!(
        consent::register().decide(&id_of(&device), true),
        Decided::Taken
    );
    wait_for(|| told.load(Ordering::SeqCst) == 1);
    wait_for(|| question(&device).is_none());
    assert_eq!(listed_roles(&main).len(), 3);
    assert_eq!(count_requests(&main), 0);
}

#[test]
fn a_linked_device_is_not_asked() {
    let (_main, linked) = main_and_linked();
    let (copy, _) = linked.copy_of();
    keep(&linked, &request_of(&copy, "Zweitrechner", 100));
    let (questions, _) = questions(&linked.device.replica, &linked.keys);

    questions.reconcile();

    assert!(question(&copy.keys.device_pubkey).is_none());
}

#[test]
fn a_request_decided_elsewhere_closes_the_question() {
    let (main, linked) = main_and_linked();
    let (copy, _) = linked.copy_of();
    keep(&main, &request_of(&copy, "Zweitrechner", 100));
    let (questions, _) = questions(&main.device.replica, &main.keys);
    let device = copy.keys.device_pubkey;
    questions.reconcile();

    decide(&main.device.replica, &main.keys, &device, false, 200).expect("refused");
    questions.reconcile();

    assert!(question(&device).is_none());
}

#[test]
fn a_request_stored_anew_under_another_name_is_asked_anew() {
    let (main, linked) = main_and_linked();
    let (copy, _) = linked.copy_of();
    keep(&main, &request_of(&copy, "Zweitrechner", 100));
    let (questions, _) = questions(&main.device.replica, &main.keys);
    let device = copy.keys.device_pubkey;
    questions.reconcile();

    keep(&main, &request_of(&copy, "Neuer Name", 200));
    questions.reconcile();

    let open = question(&device).expect("still a question");
    assert_eq!(open.facts.target.as_deref(), Some("Neuer Name"));
}
