use haex_crdt::rusqlite::params;

use super::*;
use crate::contacts::access::{GrantAction, Scope};
use crate::contacts::model::{ContactPatch, OriginKind, ValueUpsert, ValuesPatch};
use crate::contacts::service::test_support::{person, test_vault, value};
use crate::error::HaexError;
use crate::patch::Patch;
use crate::storage::query::Query;

#[path = "contacts_blocked_tests.rs"]
mod blocked;
#[path = "contacts_own_contact_tests.rs"]
mod own_contact;
#[path = "contacts_scope_tests.rs"]
mod scope;
#[path = "contacts_values_tests.rs"]
mod values;
#[path = "contacts_writes_tests.rs"]
mod writes;

fn anna() -> crate::contacts::model::ContactInput {
    person(
        "Anna",
        "Beck",
        vec![
            value("phone", "mobile", "0170 1234567"),
            value("phone", "home", "030 5550101"),
            value("email", "home", "anna@example.org"),
            value("custom", "custom:Kundennummer", "4711"),
        ],
    )
}

/// The HLC column of a value row, to see whether a write touched it.
fn value_hlc(vault: &crate::contacts::service::test_support::TestVault, value_id: &str) -> String {
    let id = value_id.to_owned();
    vault
        .db
        .read_blocking(move |q| {
            q.query_row(
                "SELECT quote(haex_hlc_no_sync) FROM haex_contacts_values WHERE id = ?1",
                params![id],
                |r| r.get::<_, String>(0),
            )
        })
        .expect("read")
        .expect("the row exists")
}

// --- The own contact, "Ich" (spec 060) ---

fn own() -> String {
    crate::contacts::ids::SELF_CONTACT_ID.to_owned()
}

fn callers() -> Vec<(&'static str, Caller)> {
    vec![
        ("user", Caller::User),
        ("builtin agent", Caller::BuiltinAgent),
        (
            "extension",
            Caller::Extension {
                id: "ext".to_owned(),
            },
        ),
    ]
}

fn all_grants() -> Vec<Grant> {
    vec![Grant::new(GrantAction::ReadWrite, Scope::All)]
}
