//! Tests of the owner of the kind `self-test` (spec 111 T009).

use super::guard::RUN;
use super::owner::SelfTestOwner;
use crate::local_data::owner::{owner_of, Owner};

#[test]
fn the_registry_knows_the_owner_of_the_self_test() {
    assert!(owner_of("self-test").is_some());
    assert!(
        owner_of("self-test-state").is_none(),
        "the protected state has no owner"
    );
}

#[test]
fn a_deletion_is_busy_while_a_run_is_active_and_free_after_it() {
    assert_eq!(SelfTestOwner.busy(), None);

    let running = RUN.begin("owner-test-run").expect("the guard is free");
    let reason = SelfTestOwner.busy().expect("busy while a run is active");
    assert!(reason.contains("owner-test-run"), "{reason}");
    let through_registry = owner_of("self-test").expect("owner").busy();
    assert_eq!(through_registry.as_deref(), Some(reason.as_str()));

    drop(running);
    assert_eq!(SelfTestOwner.busy(), None);
}
