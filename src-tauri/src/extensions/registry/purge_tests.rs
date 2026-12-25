//! What a data deletion leaves in haex-crdt's conflict log (spec 017, R11).

// The test writes a conflict entry the way haex-crdt records one and reads the log back.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use super::*;
use crate::extensions::sql::test_support::{foreign, own, tf};
use crate::passwords::test_support::open_test_vault;
use crate::storage::query;
use crate::vault_gate::VaultGate;

#[test]
fn a_data_deletion_takes_the_conflict_entries_of_its_tables_with_it() {
    let (_dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db.clone())).unwrap();
    for (table, claim) in [
        (tf("t:events"), "1/a"),
        (tf("t:events"), "3/a"),
        (tf("f:events"), "1/a"),
    ] {
        vault
            .write_blocking(move |tx| {
                tx.execute(
                    "INSERT INTO haex_conflicts (table_name, index_name, loser_pks, claim_hlc, \
                     claim_digest, winner_pks, displaced) \
                     VALUES (?1, 'i', 'l', ?2, 'd', 'w', '[]')",
                    params![table, claim],
                )
                .map(drop)
            })
            .unwrap();
    }

    let removal = Removal {
        extension_id: Uuid::new_v4(),
        prefix: own(),
        purge_data: true,
        purge_hlc: "2/a".to_owned(),
    };
    run(&vault, &removal, Uuid::new_v4()).unwrap();

    let left: Vec<(String, String)> = query::read(&db, |r| {
        r.query_map(
            "SELECT table_name, claim_hlc FROM haex_conflicts ORDER BY table_name, claim_hlc",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .unwrap();
    assert_eq!(
        left,
        [
            (tf("t:events"), "3/a".to_owned()),
            (format!("{}events", foreign()), "1/a".to_owned()),
        ]
    );
}
