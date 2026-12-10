//! Derived row keys (spec 118, research R2).
//!
//! haex-crdt 0.6 keys every synced table by one id column. A row that every device creates under
//! the same natural key, such as a vault-wide preference, gets an id derived from that key, so two
//! devices that write it concurrently reach the same row and merge cell by cell instead of
//! colliding on the `UNIQUE` index of the natural key.
//!
//! The id is haex-crdt's `derived_id` under haex-vault's one namespace, of the table name followed
//! by the old key columns with their SQLite types. Migration `0076_single_column_keys` computes the
//! same ids in SQL with `crdt_derived_id`.

use haex_crdt::rusqlite::types::Value;
use uuid::Uuid;

/// haex-vault's namespace of derived row keys. Fixed for good: migration
/// `0076_single_column_keys` spells it out, and every device must compute the same ids.
pub const ROW_ID_NAMESPACE: &str = "90727367-40e3-467e-aa64-f725b58307c8";

/// The derived key of the row of `table` whose natural key is `values`, in the order of the old
/// primary key and with their SQLite types (a BLOB key column is a [`Value::Blob`]).
pub fn row_id(table: &str, values: &[Value]) -> haex_crdt::Result<String> {
    let namespace = Uuid::parse_str(ROW_ID_NAMESPACE).map_err(haex_crdt::Error::consumer)?;
    let mut all = Vec::with_capacity(values.len() + 1);
    all.push(Value::Text(table.to_string()));
    all.extend_from_slice(values);
    Ok(haex_crdt::derived_id(&namespace, &all)?.to_string())
}

/// The SQL expression of a row's derived key, for an `INSERT`: `row_id_sql!("preferences",
/// "?1, ?2")` is `crdt_derived_id('<namespace>', 'preferences', ?1, ?2)`. The values are SQL, in
/// the order of the old primary key. The namespace is [`ROW_ID_NAMESPACE`].
macro_rules! row_id_sql {
    ($table:literal, $values:literal) => {
        concat!(
            "crdt_derived_id('90727367-40e3-467e-aa64-f725b58307c8', '",
            $table,
            "', ",
            $values,
            ")"
        )
    };
}
pub(crate) use row_id_sql;

/// [`row_id`] of a natural key of text columns.
pub fn text_row_id(table: &str, values: &[&str]) -> haex_crdt::Result<String> {
    let values: Vec<Value> = values.iter().map(|v| Value::Text(v.to_string())).collect();
    row_id(table, &values)
}

#[cfg(test)]
#[path = "row_ids_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "row_ids_merge_tests.rs"]
mod merge_tests;
