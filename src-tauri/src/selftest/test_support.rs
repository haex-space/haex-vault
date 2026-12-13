//! Shared synchronization for tests that write self-test rows while the local-data barrier is held.

use std::sync::{Arc, Mutex as StdMutex};

use async_trait::async_trait;
use tokio::sync::{Mutex, MutexGuard};

use super::run_log::LogLevelControl;
use crate::diagnostic_log::level::LogLevel;
use crate::error::Result;

static TURN: Mutex<()> = Mutex::const_new(());

/// Takes the turn from a plain test.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    TURN.blocking_lock()
}

/// Takes the turn from an async test, which may hold it across an await.
pub(crate) async fn turn_async() -> MutexGuard<'static, ()> {
    TURN.lock().await
}

/// A log level that is only a value, and remembers every level it was set to.
pub(crate) struct FakeLevel {
    pub(crate) now: StdMutex<LogLevel>,
    pub(crate) sets: StdMutex<Vec<LogLevel>>,
}

impl FakeLevel {
    pub(crate) fn at(level: LogLevel) -> Arc<Self> {
        Arc::new(Self {
            now: StdMutex::new(level),
            sets: StdMutex::new(Vec::new()),
        })
    }
}

#[async_trait]
impl LogLevelControl for FakeLevel {
    fn current(&self) -> LogLevel {
        *self.now.lock().unwrap()
    }

    async fn set(&self, level: LogLevel) -> Result<()> {
        *self.now.lock().unwrap() = level;
        self.sets.lock().unwrap().push(level);
        Ok(())
    }
}
