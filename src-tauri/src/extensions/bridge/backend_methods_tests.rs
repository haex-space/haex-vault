//! The list of host methods a backend may call (spec 110, FR-005, FR-024).

use super::allowlist::METHODS;
use super::backend_methods::BACKEND_METHODS;

/// The table of `contracts/bridge-backend.md` §2, hard-coded so a change of the list is a change
/// of this test and of the contract.
const CONTRACT: [&str; 13] = [
    "extension_database_query",
    "extension_database_execute",
    "extension_database_transaction",
    "extension_permissions_check_database",
    "extension_web_storage_get_item",
    "extension_web_storage_set_item",
    "extension_web_storage_remove_item",
    "extension_web_storage_clear",
    "extension_web_storage_keys",
    "extension_logging_write",
    "extension_logging_read",
    "extension_get_info",
    "extension_context_get",
];

#[test]
fn the_list_is_exactly_the_contracts_table() {
    let mut list: Vec<&str> = BACKEND_METHODS.to_vec();
    let mut contract = CONTRACT.to_vec();
    list.sort_unstable();
    contract.sort_unstable();
    assert_eq!(list, contract);
}

#[test]
fn every_method_of_the_list_exists_in_the_allowlist() {
    for name in BACKEND_METHODS {
        assert!(
            METHODS.iter().any(|method| method.name == *name),
            "{name} is not a bridge method"
        );
    }
}

#[test]
fn a_backend_cannot_start_a_backend() {
    assert!(!BACKEND_METHODS.contains(&"extension_backend_call"));
    assert!(
        METHODS
            .iter()
            .any(|method| method.name == "extension_backend_call"),
        "the frame's method exists, only the backend's list lacks it"
    );
}

/// Only methods of these modules may be on the list: the SQL and permission checks, the
/// extension's own key-value store and log, and what it may know about itself. Nothing that opens
/// a window, reaches the file system, the network, a shell, mail, passwords, contacts, peers, a
/// model or the header can be added without changing this test.
#[test]
fn the_list_holds_only_methods_of_the_allowed_modules() {
    const ALLOWED: [&str; 5] = [
        "::bridge::database",
        "::bridge::permissions",
        "::bridge::methods",
        "::extensions::kv",
        "::extensions::logs",
    ];
    for name in BACKEND_METHODS {
        let method = METHODS
            .iter()
            .find(|method| method.name == *name)
            .expect("in the allowlist");
        assert!(
            ALLOWED
                .iter()
                .any(|allowed| method.module.ends_with(allowed)),
            "{name} lives in {}, which a backend may not use",
            method.module
        );
    }
}
