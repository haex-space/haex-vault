//! Ends a start or a run that fails: terminates the child, drains stderr and classifies the error.

use tokio_util::task::AbortOnDropHandle;

use super::super::autonomy::{self, AutonomyMode};
use super::super::process::ChildLifecycle;
use super::super::DelegateVendor;
use crate::adapters::AdapterError;

/// Terminates `child`, drains `stderr_task`, aborts `listener_task` (if
/// any), and classifies the collected stderr against `autonomy_mode`
/// (tasks.md T009/T022): a recognized unsupported-mode rejection becomes
/// `AdapterError::Unavailable`; otherwise `fallback` (with the stderr text
/// appended, if any) becomes the reason of a generic `AdapterError::Http`.
/// Called on every startup failure path below regardless of mode — a
/// spawned child and its background tasks must not be left running just
/// because the failure happened before the read up to the init line
/// (code review). The unsupported-mode classification itself still only
/// ever matches in practice for `Ungated`: `Standard`/`GatedPermissive`
/// send `--permission-mode default`, a value every `claude` accepts, so
/// their failures always fall through to the generic `Http` case.
pub(super) async fn classify_exit_error(
    child: &mut ChildLifecycle,
    stderr_task: tokio::task::JoinHandle<Vec<u8>>,
    listener_task: Option<AbortOnDropHandle<()>>,
    autonomy_mode: AutonomyMode,
    fallback: &str,
) -> AdapterError {
    child.terminate_and_reap().await;
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    if let Some(task) = listener_task {
        task.abort();
        let _ = task.await;
    }
    let stderr_text = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    if let Some(unavailable) =
        autonomy::classify_autonomy_spawn_error(DelegateVendor::Claude, autonomy_mode, &stderr_text)
    {
        return AdapterError::Unavailable {
            reason: unavailable.to_string(),
        };
    }
    let reason = if stderr_text.is_empty() {
        fallback.to_string()
    } else {
        format!("{fallback}: {stderr_text}")
    };
    AdapterError::Http { reason }
}

/// Ends a start that is refused before its stream exists: the child, its stderr reader and the
/// approval listener (if any) end with it.
pub(super) async fn abandon_start(
    child: &mut ChildLifecycle,
    stderr_task: tokio::task::JoinHandle<Vec<u8>>,
    listener_task: Option<AbortOnDropHandle<()>>,
) {
    child.terminate_and_reap().await;
    stderr_task.abort();
    let _ = stderr_task.await;
    if let Some(task) = listener_task {
        task.abort();
        let _ = task.await;
    }
}
