//! Parsing one statement of extension SQL.
//!
//! Ported from haex-space/haex-vault-legacy `8dce379d94e18fcd42c3b73686a06f984ca3f574`,
//! `src-tauri/src/database/core/parsing.rs` (`parse_sql_statements`) and
//! `src-tauri/src/extension/database/planner.rs` (`parse_single_statement`). Changed: the SQL is
//! parsed as written (haex-vault 2.x (Legacy) collapsed all whitespace first, which also changed string
//! literals), and exactly one statement is accepted.

use std::collections::HashSet;
use std::ops::ControlFlow;

use haex_crdt::sqlparser::ast::{
    Expr, IndexColumn, Statement, TableConstraint, ValueWithSpan, Visit, Visitor,
};
use haex_crdt::sqlparser::dialect::SQLiteDialect;
use haex_crdt::sqlparser::parser::Parser;
use haex_crdt::sqlparser::tokenizer::{Token, Tokenizer};

use crate::extensions::error::{BridgeError, ExtensionErrorCode};

pub(crate) fn violation(message: impl Into<String>) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::SecurityViolation, message)
}

/// Exactly one statement, else 1000.
pub fn parse_one(sql: &str) -> Result<Statement, BridgeError> {
    let mut statements = Parser::parse_sql(&SQLiteDialect {}, sql)
        .map_err(|e| violation(format!("SQL not understood: {e}")))?;
    if statements.len() != 1 {
        return Err(violation("exactly one statement is allowed"));
    }
    Ok(statements.remove(0))
}

/// The columns of an index or of a key constraint that `statement` declares.
fn index_columns(statement: &Statement) -> Vec<&IndexColumn> {
    match statement {
        Statement::CreateIndex(create) => create.columns.iter().collect(),
        Statement::CreateTable(create) => create
            .constraints
            .iter()
            .flat_map(|constraint| match constraint {
                TableConstraint::PrimaryKey(key) => key.columns.as_slice(),
                TableConstraint::Unique(key) => key.columns.as_slice(),
                _ => &[],
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where the string literals that `statement` uses as values start (line, column).
fn value_starts(statement: &Statement) -> HashSet<(u64, u64)> {
    struct Starts(HashSet<(u64, u64)>);
    impl Visitor for Starts {
        type Break = ();
        fn pre_visit_value(&mut self, value: &ValueWithSpan) -> ControlFlow<()> {
            self.0
                .insert((value.span.start.line, value.span.start.column));
            ControlFlow::Continue(())
        }
    }
    let mut starts = Starts(HashSet::new());
    let _ = statement.visit(&mut starts);
    // SQLite takes a string that is a whole indexed column for the name of that column.
    for column in index_columns(statement) {
        let mut expr = &column.column.expr;
        while let Expr::Nested(inner) | Expr::Collate { expr: inner, .. } = expr {
            expr = inner;
        }
        if let Expr::Value(value) = expr {
            starts
                .0
                .remove(&(value.span.start.line, value.span.start.column));
        }
    }
    starts.0
}

/// Every identifier and keyword of the SQL with its quoting removed; string literals are left out.
/// SQLite also takes `'name'` where a name belongs, so a single-quoted string that `statement`,
/// parsed from `sql`, does not use as a value counts as an identifier.
pub fn words(sql: &str, statement: &Statement) -> Result<Vec<String>, BridgeError> {
    let values = value_starts(statement);
    let tokens = Tokenizer::new(&SQLiteDialect {}, sql)
        .tokenize_with_location()
        .map_err(|e| violation(format!("SQL not understood: {e}")))?;
    Ok(tokens
        .into_iter()
        .filter_map(|token| match token.token {
            Token::Word(word) => Some(word.value),
            Token::SingleQuotedString(name)
                if !values.contains(&(token.span.start.line, token.span.start.column)) =>
            {
                Some(name)
            }
            _ => None,
        })
        .collect())
}

/// Whether the statement returns rows: a query, or a write with `RETURNING`.
pub fn returns_rows(statement: &Statement) -> bool {
    match statement {
        Statement::Query(_) => true,
        Statement::Insert(insert) => insert.returning.is_some(),
        Statement::Update(update) => update.returning.is_some(),
        Statement::Delete(delete) => delete.returning.is_some(),
        _ => false,
    }
}
