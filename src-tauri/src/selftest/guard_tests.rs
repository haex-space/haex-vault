//! Tests of the one-run guard (spec 111 T002, FR-019).

use super::guard::RunGuard;

#[test]
fn a_second_run_is_refused_while_the_first_holds_the_guard() {
    let guard = RunGuard::new();
    let first = guard.begin("run-1").expect("the first run starts");
    assert_eq!(guard.active().as_deref(), Some("run-1"));

    let refused = guard.begin("run-2").err().expect("the second is refused");
    assert!(refused.to_string().contains("run-1"), "{refused}");

    drop(first);
    assert_eq!(guard.active(), None);
    guard.begin("run-2").expect("free again after the end");
}
