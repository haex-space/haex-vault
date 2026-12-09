//! Tests for the access rules of the password manager (spec 034, `contracts/access.md` Z1–Z9 and
//! Z11–Z13). The module is pure, so the cases need no database; the same table is run for every
//! caller that is not `User` (FR-032).

use super::access::{
    authorize_create, authorize_delete, authorize_list, authorize_read, authorize_unassigned,
    authorize_update, require_user, sees_owned, Caller, Denied, Grant, GrantAction, ItemState,
    ListView, Scope,
};

#[path = "access_grant_coverage_tests.rs"]
mod grant_coverage;
#[path = "access_scopes_and_hidden_entries_tests.rs"]
mod scopes_and_hidden_entries;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn read(tags: &[&str]) -> Grant {
    Grant::new(GrantAction::Read, Scope::tags(tags.iter().copied()))
}

fn write(tags: &[&str]) -> Grant {
    Grant::new(GrantAction::ReadWrite, Scope::tags(tags.iter().copied()))
}

fn item<'a>(tags: &'a [String]) -> ItemState<'a> {
    ItemState {
        tags,
        in_trash: false,
        owner: None,
        login: true,
    }
}

fn trashed<'a>(tags: &'a [String]) -> ItemState<'a> {
    ItemState {
        tags,
        in_trash: true,
        owner: None,
        login: true,
    }
}

fn owned<'a>(tags: &'a [String], owner: &'a str) -> ItemState<'a> {
    ItemState {
        tags,
        in_trash: false,
        owner: Some(owner),
        login: true,
    }
}

/// The callers that are not the user and not the built-in agent: they follow the same grant rules.
fn outside_callers() -> Vec<Caller> {
    vec![
        Caller::Extension {
            id: "ext-1".to_string(),
        },
        Caller::ExternalAgent {
            id: "agent-1".to_string(),
        },
        Caller::Internal { feature: "test" },
        // Spec 049: a browser extension through the External Bridge.
        Caller::BrowserClient {
            id: "3f1c0000000000000000000000000000".to_string(),
        },
    ]
}
