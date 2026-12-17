//! Deleting an extension's device-local data (spec 112 T051, FR-014, FR-015, SC-009): the declared
//! tables go like any clearable kind; the rest only with the person's acknowledgement, never by
//! "delete everything", and only that extension's undeclared device-local tables go.

// The tests read and fill tables of a migrated vault on its raw connection.
#![allow(clippy::disallowed_methods)]

use super::clear::{authorize, authorize_at_risk, clear_kind, ClearEnv, Refusal};
use super::clear_all::kinds_to_clear;
use super::extension_kinds_tests::{
    create_with_row, id_of, install, table_of, DECLARES_CACHE, KEY, OTHER_KEY,
};
use super::list_tests::{fixture, insert_rows, Fixture};
use super::KindId;
use crate::error::HaexError;

/// Every value of every row of `table` as one text, to see that a table is unchanged; `""` when it
/// has no rows.
fn content(f: &Fixture, table: &str) -> String {
    f.db.with_connection(|conn| {
        let mut statement = conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
        let columns = statement.column_count();
        let rows = statement
            .query_map([], |row| {
                (0..columns)
                    .map(|index| row.get_ref(index).map(|value| format!("{value:?}")))
                    .collect::<Result<Vec<_>, _>>()
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .iter()
            .map(|row| row.join("|"))
            .collect::<Vec<_>>()
            .join(";"))
    })
    .expect("content")
}

/// The device-local data of two extensions, a synced table of the first, and a core kind with rows.
fn seeded() -> Fixture {
    let f = fixture();
    install(&f, Some(DECLARES_CACHE), "installed");
    create_with_row(&f, &table_of(KEY, "cache_no_sync"), "rebuilt when needed");
    create_with_row(&f, &table_of(KEY, "keys_no_sync"), "only on this device");
    create_with_row(&f, &table_of(KEY, "notes"), "synced");
    create_with_row(
        &f,
        &table_of(OTHER_KEY, "keys_no_sync"),
        "the other extension",
    );
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 2, "core");
        Ok(())
    })
    .expect("core rows");
    f
}

#[test]
fn an_at_own_risk_kind_is_refused_without_the_acknowledgement() {
    let id = KindId::extension_data(id_of(KEY));
    let refused = Refusal::NeedsAcknowledgement(id.as_str().to_owned());
    assert_eq!(authorize(id.as_str()), Err(refused.clone()));
    assert_eq!(authorize_at_risk(id.as_str(), false), Err(refused.clone()));
    assert!(matches!(
        HaexError::from(refused),
        HaexError::LocalDataNeedsAcknowledgement { kind_id } if kind_id == id.as_str()
    ));
    assert!(authorize_at_risk(id.as_str(), true).is_ok());
}

#[test]
fn the_acknowledgement_does_not_open_a_protected_kind() {
    assert_eq!(
        authorize_at_risk("device-keys", true),
        Err(Refusal::Protected("device-keys".to_owned()))
    );
}

#[test]
fn with_the_acknowledgement_only_the_undeclared_device_tables_of_that_extension_go() {
    let f = seeded();
    let cache = table_of(KEY, "cache_no_sync");
    let synced = table_of(KEY, "notes");
    let other = table_of(OTHER_KEY, "keys_no_sync");
    let before = [
        &cache,
        &synced,
        &other,
        &"haex_mcp_agent_log_no_sync".to_owned(),
    ]
    .map(|table| content(&f, table));

    let target =
        authorize_at_risk(KindId::extension_data(id_of(KEY)).as_str(), true).expect("acknowledged");
    clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, None).expect("deleted");

    assert_eq!(content(&f, &table_of(KEY, "keys_no_sync")), "");
    let after = [
        &cache,
        &synced,
        &other,
        &"haex_mcp_agent_log_no_sync".to_owned(),
    ]
    .map(|table| content(&f, table));
    assert_eq!(
        after, before,
        "the declared table, the synced table, the other extension and the core are unchanged"
    );
}

#[test]
fn the_declared_tables_go_without_an_acknowledgement_and_leave_the_rest() {
    let f = seeded();
    let keys = content(&f, &table_of(KEY, "keys_no_sync"));

    let target = authorize(KindId::extension_cache(id_of(KEY)).as_str()).expect("clearable");
    clear_kind(&ClearEnv::standard(&f.db, &f.roots), &target, None).expect("deleted");

    assert_eq!(content(&f, &table_of(KEY, "cache_no_sync")), "");
    assert_eq!(content(&f, &table_of(KEY, "keys_no_sync")), keys);
}

#[test]
fn delete_everything_takes_the_declared_tables_and_never_an_at_own_risk_kind() {
    let id = id_of(KEY);
    let confirmed = [
        "agent-log".to_owned(),
        KindId::extension_data(id).to_string(),
        KindId::extension_cache(id).to_string(),
        KindId::extension_cache(id).to_string(),
    ];
    let planned: Vec<String> = kinds_to_clear(&confirmed, false)
        .into_iter()
        .map(|target| target.kind.to_string())
        .collect();
    assert_eq!(
        planned,
        [
            "agent-log".to_owned(),
            KindId::extension_cache(id).to_string()
        ]
    );
}
