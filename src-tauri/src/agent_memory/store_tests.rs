//! Tests for the table of pages (spec 097 data-model.md, T012), against an opened test vault.

// The doubled title is seeded below the store, as a sync would bring it.
#![allow(clippy::disallowed_methods)]

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::super::check::{CheckError, Field};
use super::super::limits::{LimitError, BODY_MAX_CHARS, MAX_PAGES};
use super::super::{Author, AuthorKind};
use super::*;
use crate::agent_profiles::test_support::{vault, Vault};

#[path = "store_limits_and_errors_tests.rs"]
mod limits_and_errors;
#[path = "store_pages_tests.rs"]
mod pages;
#[path = "store_writes_tests.rs"]
mod writes;

fn model(device: Uuid) -> Author {
    Author {
        kind: AuthorKind::Model,
        key: Some("model:p1:qwen".to_owned()),
        name: "Qwen3.5 4B".to_owned(),
        device,
    }
}

async fn add(v: &Vault, title: &str, description: &str, body: &str, now: i64) -> Page {
    let (author, title, description, body) = (
        Author::user(v.device),
        title.to_owned(),
        description.to_owned(),
        body.to_owned(),
    );
    v.db.write(move |tx| {
        settle(add_page(
            tx,
            &author,
            now,
            &NewPage {
                title: &title,
                description: &description,
                body: &body,
            },
        ))
    })
    .await
    .expect("write")
    .expect("added")
}

async fn try_write<T: Send + 'static>(
    v: &Vault,
    f: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> Result<T, MemoryError> + Send + 'static,
) -> Result<T, MemoryError> {
    v.db.write(move |tx| settle(f(tx))).await.expect("write")
}

async fn pages(v: &Vault) -> Vec<Page> {
    v.db.read(|q| list(q)).await.expect("read")
}
