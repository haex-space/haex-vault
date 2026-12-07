//! What only the tests need of `exec`: helpers that are no part of the app.

use super::*;

/// The authorizer alone, for the bypass corpus (T052): the statement skips the pre-check and the
/// permission decision; only what the authorizer needs is taken from the syntax tree.
pub(crate) fn prepare_unchecked(sql: &str, params: Vec<SqlValue>) -> Checked {
    use haex_crdt::sqlparser::dialect::SQLiteDialect;
    use haex_crdt::sqlparser::parser::Parser;
    let parsed = Parser::parse_sql(&SQLiteDialect {}, sql).ok();
    let only = parsed.as_ref().filter(|s| s.len() == 1).map(|s| &s[0]);
    Checked {
        sql: sql.to_owned(),
        params,
        returns_rows: only.is_some_and(returns_rows),
        is_query: matches!(only, Some(haex_crdt::sqlparser::ast::Statement::Query(_))),
        is_insert: matches!(only, Some(haex_crdt::sqlparser::ast::Statement::Insert(_))),
        ctes: only.map(cte_names).unwrap_or_default(),
        writable: only
            .and_then(|s| super::super::ast_check::write_targets(s).ok())
            .unwrap_or_default()
            .into_iter()
            .collect(),
    }
}
