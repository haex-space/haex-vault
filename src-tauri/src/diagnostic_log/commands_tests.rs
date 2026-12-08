//! The switch of the level and the start and end of the log of a vault (spec 098 T015). The log
//! and the level are process-wide, so each test takes `TEST_LOCK` and ends the log when done.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use haex_crdt::rusqlite::params;
use log::{Level, LevelFilter};
use tokio::sync::MutexGuard;

use super::*;
use crate::diagnostic_log::{end, expiry_running, start, status, TEST_LOCK};
use crate::passwords::test_support::open_test_vault;

#[path = "commands_level_tests.rs"]
mod level;
#[path = "commands_snapshot_tests.rs"]
mod snapshot;
#[path = "commands_startup_tests.rs"]
mod startup;
#[path = "commands_timer_tests.rs"]
mod timer;
#[path = "commands_ui_messages_tests.rs"]
mod ui_messages;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

struct Fixture {
    _lock: MutexGuard<'static, ()>,
    _vault_dir: tempfile::TempDir,
    logs: tempfile::TempDir,
    db: VaultDb,
    gate: VaultGate,
    events: Arc<Mutex<Vec<DiagnosticLogStatus>>>,
    emit: Emitter,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        end();
    }
}

impl Fixture {
    async fn new() -> Self {
        let lock = TEST_LOCK.lock().await;
        end();
        let (vault_dir, db) = open_test_vault();
        let gate = VaultGate::new();
        let db = gate.vault_db(Arc::new(db)).unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let emit: Emitter = Arc::new(move |status| seen.lock().unwrap().push(status));
        Self {
            _lock: lock,
            _vault_dir: vault_dir,
            logs: tempfile::tempdir().unwrap(),
            db,
            gate,
            events,
            emit,
        }
    }

    fn folder(&self) -> std::path::PathBuf {
        self.logs.path().join("logs")
    }

    async fn start(&self) {
        start(&self.db, &self.gate, &self.folder(), &self.emit).await;
    }

    async fn switch(&self, level: LogLevel) -> DiagnosticLogStatus {
        switch_level(&self.db, &self.gate, level, &self.emit)
            .await
            .unwrap()
    }

    fn events(&self) -> Vec<DiagnosticLogStatus> {
        self.events.lock().unwrap().clone()
    }

    fn stored(&self) -> expiry::Judged {
        let now = now_ms();
        self.db
            .read_blocking(move |q| expiry::read(q, now, expiry::run_id()).map_err(Into::into))
            .unwrap()
    }

    fn store_raw(&self, level: &'static str, until: Option<i64>, run: Option<&'static str>) {
        #[allow(clippy::disallowed_methods)]
        self.db
            .database()
            .with_connection(|conn| {
                conn.execute(
                    "INSERT INTO haex_diagnostic_log_no_sync (id, level, until_ms, run_id) \
                     VALUES (1, ?1, ?2, ?3) \
                     ON CONFLICT(id) DO UPDATE SET level = excluded.level, \
                     until_ms = excluded.until_ms, run_id = excluded.run_id",
                    params![level, until, run],
                )?;
                Ok(())
            })
            .unwrap();
    }

    #[allow(clippy::disallowed_methods)]
    fn execute_sql(&self, sql: &str) {
        let sql = sql.to_owned();
        self.db
            .database()
            .with_connection(|conn| {
                conn.execute_batch(&sql)?;
                Ok(())
            })
            .unwrap();
    }
}

fn sources_below(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources_below(&path, extension, out);
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let is_test = name.contains("_tests.") || name.contains("test_support");
        if name.ends_with(extension) && !is_test {
            out.push(path);
        }
    }
}

fn write_file(folder: &Path, name: &str, text: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join(name), text).unwrap();
}
