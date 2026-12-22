//! The hidden-models preference (spec 121 FR-022): a list per provider that reads back as stored,
//! reads as empty when damaged, and is removed when it empties.

use std::collections::BTreeSet;

use uuid::Uuid;

use super::hidden_models::{hidden_everywhere, hidden_of, key, parse, store, KEY_PREFIX};
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    (
        dir,
        VaultGate::new().vault_db(std::sync::Arc::new(db)).unwrap(),
    )
}

fn ids(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn a_damaged_or_missing_value_reads_as_empty() {
    assert!(parse(None).is_empty());
    assert!(parse(Some("")).is_empty());
    assert!(parse(Some("{\"a\":1}")).is_empty());
    assert!(parse(Some("[1,2]")).is_empty());
    assert_eq!(parse(Some("[\"a\",\"b\",\"a\"]")), ids(&["a", "b"]));
}

#[test]
fn what_is_stored_reads_back_per_provider_and_across_providers() {
    let (_dir, db) = vault();
    let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
    assert!(key(one).starts_with(KEY_PREFIX));

    db.write_blocking(|tx| {
        store(tx, one, &ids(&["x", "y"]))?;
        store(tx, two, &ids(&["z"]))
    })
    .unwrap();

    assert_eq!(
        db.read_blocking(|q| hidden_of(q, one)).unwrap(),
        ids(&["x", "y"])
    );
    assert_eq!(
        db.read_blocking(|q| hidden_of(q, two)).unwrap(),
        ids(&["z"])
    );
    assert_eq!(
        db.read_blocking(|q| hidden_everywhere(q)).unwrap(),
        ids(&["x", "y", "z"])
    );
}

#[test]
fn an_empty_set_removes_the_preference() {
    let (_dir, db) = vault();
    let provider = Uuid::new_v4();
    db.write_blocking(|tx| store(tx, provider, &ids(&["x"])))
        .unwrap();
    db.write_blocking(|tx| store(tx, provider, &BTreeSet::new()))
        .unwrap();

    assert!(db
        .read_blocking(|q| hidden_of(q, provider))
        .unwrap()
        .is_empty());
    assert!(db
        .read_blocking(|q| hidden_everywhere(q))
        .unwrap()
        .is_empty());
}
