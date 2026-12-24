//! Shared synchronization for tests that write self-test rows while the local-data barrier is held.

use std::sync::{Arc, Mutex as StdMutex};

use async_trait::async_trait;
use tokio::sync::{Mutex, MutexGuard};

use super::extension_discovery::TestExtension;
use super::run_log::LogLevelControl;
use crate::diagnostic_log::level::LogLevel;
use crate::error::Result;
use crate::extensions::agent_tools::defs::ExtensionToolDef;
use crate::extensions::bundle::{ManifestTool, SelftestSuite, ToolEffect};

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

/// An extension that delivers the suites `files` and `media`, calling the tool `tool`.
pub(crate) fn test_extension(tool: &str) -> TestExtension {
    let id = uuid::Uuid::new_v4();
    let suite = |id: &str, name: &str| SelftestSuite {
        id: id.to_owned(),
        name: name.to_owned(),
    };
    TestExtension {
        id,
        name: "selftest".to_owned(),
        title: "Self-test".to_owned(),
        public_key: "k".to_owned(),
        suites: vec![suite("files", "Files"), suite("media", "Media")],
        def: ExtensionToolDef {
            extension_id: id,
            extension_title: "Self-test".to_owned(),
            extension_description: None,
            tool: ManifestTool {
                name: tool.to_owned(),
                title_de: "Lauf".to_owned(),
                title_en: "Run".to_owned(),
                description: "Runs a suite".to_owned(),
                input_schema: serde_json::json!({ "type": "object" }),
                effect: ToolEffect::Read,
                examples_de: vec![],
                examples_en: vec![],
                supported: true,
            },
            model_name: "x_selftest_run".to_owned(),
            always_ask: false,
            dev: false,
            namesake_key: None,
        },
        table: "k__selftest__selftest_results_no_sync".to_owned(),
    }
}
