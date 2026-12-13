use haex_crdt::rusqlite::types::Value;

use super::*;
use crate::sync::test_support::open_vault;

/// What the migration's SQL function computes for the same key.
fn sql_row_id(db: &haex_crdt::Database, table: &str, values: &[Value]) -> String {
    let placeholders: Vec<String> = (0..values.len()).map(|i| format!("?{}", i + 3)).collect();
    let sql = format!(
        "SELECT crdt_derived_id(?1, ?2, {})",
        placeholders.join(", ")
    );
    let mut params: Vec<Value> = vec![
        Value::Text(ROW_ID_NAMESPACE.to_string()),
        Value::Text(table.to_string()),
    ];
    params.extend_from_slice(values);
    db.read(|conn| {
        let refs: Vec<&dyn haex_crdt::rusqlite::ToSql> = params
            .iter()
            .map(|v| v as &dyn haex_crdt::rusqlite::ToSql)
            .collect();
        Ok(conn.query_row(&sql, refs.as_slice(), |r| r.get::<_, String>(0))?)
    })
    .expect("crdt_derived_id")
}

#[test]
fn the_rust_and_the_sql_function_give_the_same_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let device = "6f1e2d3c-4b5a-4978-8a6b-5c4d3e2f1a0b".to_string();
    let cases: Vec<(&str, Vec<Value>)> = vec![
        (
            "preferences",
            vec![Value::Text(device.clone()), Value::Text("ui.theme".into())],
        ),
        (
            "vault_key_envelopes",
            vec![Value::Blob(vec![1, 2, 3]), Value::Blob(vec![0xff; 32])],
        ),
        (
            "haex_passwords_pass_details",
            vec![Value::Text("item-1".into())],
        ),
        (
            "extension_kv",
            vec![
                Value::Text(device.clone()),
                Value::Text("ext".into()),
                Value::Text("k".into()),
            ],
        ),
    ];
    for (table, values) in cases {
        let rust = row_id(table, &values).expect("row_id");
        let sql = sql_row_id(&db, table, &values);
        assert_eq!(rust, sql, "row id of {table} {values:?}");
    }
}

#[test]
fn the_table_name_and_the_value_types_tell_ids_apart() {
    let text = text_row_id("preferences", &["a", "b"]).unwrap();
    assert_ne!(text, text_row_id("extension_kv", &["a", "b"]).unwrap());
    assert_ne!(text, text_row_id("preferences", &["ab", ""]).unwrap());
    let blob = row_id(
        "preferences",
        &[Value::Blob(b"a".to_vec()), Value::Text("b".into())],
    )
    .unwrap();
    assert_ne!(text, blob);
}

#[test]
fn a_pinned_vector_keeps_the_ids_stable() {
    // Every device and every migrated vault depends on these ids; a change here breaks sync.
    assert_eq!(
        text_row_id(
            "preferences",
            &["00000000-0000-0000-0000-000000000000", "k"]
        )
        .unwrap(),
        PINNED_PREFERENCES_ID,
    );
}

/// `row_id("preferences", ["00000000-0000-0000-0000-000000000000", "k"])`.
const PINNED_PREFERENCES_ID: &str = "4cc2cbec-b9e0-5b61-9393-fce6834c5e7a";

#[test]
fn the_sql_macro_spells_the_namespace_of_the_rust_function() {
    assert_eq!(
        row_id_sql!("preferences", "?1, ?2"),
        format!("crdt_derived_id('{ROW_ID_NAMESPACE}', 'preferences', ?1, ?2)")
    );
}
