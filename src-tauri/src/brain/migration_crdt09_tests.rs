use super::{brain_tables, count, fill, open, this_device, ROWS};
use haex_crdt::rusqlite::params;

#[test]
fn archive_report_uses_a_merge_index() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);

    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM pragma_index_list('archive_location_report') \
             WHERE name = 'archive_location_report_merge' AND \"unique\" = 1",
        ),
        1,
        "the composite uniqueness rule is a CRDT merge index",
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM pragma_index_list('archive_location_report') \
             WHERE name = 'sqlite_autoindex_archive_location_report_2'",
        ),
        0,
        "the old inline unique constraint was removed",
    );
}

#[test]
fn claim_derivation_uses_a_merge_index() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);

    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM pragma_index_list('claim_derivation') \
             WHERE name = 'claim_derivation_merge' AND \"unique\" = 1",
        ),
        1,
        "the composite uniqueness rule is a CRDT merge index",
    );
    assert_eq!(
        count(
            &db,
            "SELECT COUNT(*) FROM pragma_index_list('claim_derivation') \
             WHERE name = 'sqlite_autoindex_claim_derivation_2'",
        ),
        0,
        "the old inline unique constraint was removed",
    );
}

#[test]
fn brain_unique_rules_use_merge_indexes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);

    for (table, index) in [
        ("wiki", "wiki_merge"),
        ("page", "page_merge"),
        ("page_link", "page_link_merge"),
        ("structured_value", "structured_value_merge"),
        ("claim_quote", "claim_quote_merge"),
        ("claim_frame", "claim_frame_merge"),
        ("claim_derivation", "claim_derivation_merge"),
        ("proposal_payload_removal", "proposal_payload_removal_merge"),
        ("removed_content_blob", "removed_content_blob_merge"),
        ("full_copy", "full_copy_merge"),
        ("full_copy_extraction", "full_copy_extraction_merge"),
        ("relies_on", "relies_on_merge"),
    ] {
        assert_eq!(
            count(
                &db,
                &format!(
                    "SELECT COUNT(*) FROM pragma_index_list('{table}') \
                     WHERE name = '{index}' AND \"unique\" = 1",
                ),
            ),
            1,
            "{table} has its explicit CRDT merge index",
        );
        assert_eq!(
            count(
                &db,
                &format!(
                    "SELECT COUNT(*) FROM pragma_index_list('{table}') \
                     WHERE origin = 'u' AND \"unique\" = 1",
                ),
            ),
            0,
            "{table} has no incompatible inline unique index",
        );
    }
}

#[test]
fn archive_report_merge_migration_keeps_its_applied_content() {
    use sha2::{Digest, Sha256};

    let sql = include_str!("migrations/vault_0001_archive_location_report_merge.sql");
    let actual: String = Sha256::digest(sql.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        actual, "53fe258c2e058b4072c8039c32686a34e9c2918a756b92952ebbc46ce64bc2c6",
        "a change goes into a new numbered migration",
    );
}

#[test]
fn a_row_lands_in_every_synchronised_brain_table() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open(dir.path(), true);
    let device = this_device(&db, dir.path());

    db.write(|tx| {
        for (table, columns, values) in ROWS {
            let values = fill(values, device);
            tx.execute(
                &format!("INSERT INTO {table} ({columns}) VALUES ({values})"),
                params![],
            )?;
        }
        Ok(())
    })
    .expect("write a row into every synchronised brain table");

    for table in brain_tables()
        .into_iter()
        .filter(|t| !t.ends_with("_no_sync"))
    {
        assert!(
            ROWS.iter().any(|(t, _, _)| *t == table.as_str()),
            "{table} has a row"
        );
        let unstamped = count(
            &db,
            &format!("SELECT COUNT(*) FROM {table} WHERE haex_hlc_no_sync IS NULL"),
        );
        let rows = count(&db, &format!("SELECT COUNT(*) FROM {table}"));
        assert!(
            rows > 0 && unstamped == 0,
            "{table}: haex-crdt stamped its rows"
        );
    }
}
