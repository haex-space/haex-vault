//! SQL of migration `0076_selftest` (spec 111, data-model.md): the state, the runs and the results of
//! the device self-test.
//!
//! All three tables are `_no_sync` (ADR 0001 exception, as ADR 0026 for the chat ratchet): they hold
//! device details and must not reach another device. They travel with a copy of the vault file, which
//! the spec accepts (FR-007). The state table is its own kind in the registry of spec 112, protected,
//! so that "delete all results" cannot end a declaration. [`super::migrations::HAEX_TRIGGER_VERSION`]
//! stays.

/// The migration `0076_selftest`; registered in [`super::migrations::haex_migration_source`].
///
/// `selftest_state_no_sync` has exactly one row (`CHECK (id = 1)`), inserted here so a read never
/// meets an empty table. A result belongs to a run and goes with it (`ON DELETE CASCADE`).
pub const SELFTEST_0076: &str = r#"CREATE TABLE selftest_state_no_sync (
  id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
  declared INTEGER NOT NULL DEFAULT 0,
  declared_at_ms INTEGER,
  reference_device INTEGER NOT NULL DEFAULT 0,
  level_before TEXT,
  active_run TEXT
);
--> statement-breakpoint
INSERT INTO selftest_state_no_sync (id) VALUES (1);
--> statement-breakpoint
CREATE TABLE selftest_runs_no_sync (
  run_id TEXT PRIMARY KEY NOT NULL,
  started_at_ms INTEGER NOT NULL,
  ended_at_ms INTEGER,
  state TEXT NOT NULL,
  vault_kind TEXT NOT NULL,
  summary_json TEXT,
  environment_json TEXT,
  report_file TEXT
);
--> statement-breakpoint
CREATE TABLE selftest_results_no_sync (
  run_id TEXT NOT NULL REFERENCES selftest_runs_no_sync(run_id) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  suite TEXT NOT NULL,
  check_id TEXT NOT NULL,
  name TEXT NOT NULL,
  outcome TEXT NOT NULL,
  duration_ms INTEGER NOT NULL,
  detail TEXT,
  tried TEXT,
  value REAL,
  unit TEXT,
  target REAL,
  judged INTEGER NOT NULL DEFAULT 0,
  source TEXT NOT NULL,
  PRIMARY KEY (run_id, seq)
);"#;
