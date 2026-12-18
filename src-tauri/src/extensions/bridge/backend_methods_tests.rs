//! What a backend may call (spec 110, FR-009, FR-025): everything its frame may, except starting
//! a backend.

use super::allowlist::all_methods;
use super::backend_methods::{backend_allows, NOT_FOR_BACKENDS};

#[test]
fn only_starting_a_backend_and_the_web_socket_calls_are_kept_from_backends() {
    // The names are hard-coded: growing the list changes this test and the contract.
    assert_eq!(
        NOT_FOR_BACKENDS,
        [
            "extension_backend_call",
            "extension_web_socket_open",
            "extension_web_socket_send",
            "extension_web_socket_ack",
            "extension_web_socket_close",
        ]
    );
}

/// Spec 123 FR-020: a connection belongs to the frame that opened it; a backend has none. Its
/// HTTP, `extension_web_fetch`, stays allowed.
#[test]
fn a_backend_cannot_open_or_use_a_web_socket_but_can_fetch() {
    for name in [
        "extension_web_socket_open",
        "extension_web_socket_send",
        "extension_web_socket_ack",
        "extension_web_socket_close",
    ] {
        assert!(
            !backend_allows(name),
            "{name} must not be allowed for a backend"
        );
    }
    assert!(backend_allows("extension_web_fetch"));
}

#[test]
fn every_excluded_name_is_a_bridge_method() {
    for name in NOT_FOR_BACKENDS {
        assert!(
            all_methods().any(|method| method.name == *name),
            "{name} is not a bridge method"
        );
    }
}

#[test]
fn every_bridge_method_is_allowed_unless_it_is_excluded() {
    for method in all_methods() {
        let excluded = NOT_FOR_BACKENDS.contains(&method.name);
        assert_eq!(
            backend_allows(method.name),
            !excluded,
            "{} must be allowed exactly when it is not excluded",
            method.name
        );
    }
}

#[test]
fn an_invented_name_is_not_allowed() {
    assert!(!backend_allows("extension_does_not_exist"));
    assert!(!backend_allows(""));
}
