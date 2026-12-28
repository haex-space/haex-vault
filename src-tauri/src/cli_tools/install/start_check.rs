//! The start check of an unpacked tool: running the program once under a time limit and asking for its version, retrying while the program is busy.

use super::super::runtime::DelegateRuntime;
use super::{io_error, InstallContext, InstallError};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// How long the start check may take.
pub(super) const START_CHECK_TIMEOUT: Duration = Duration::from_secs(60);

/// How often the start check tries to start a program that is busy, and the wait between tries.
pub(super) const BUSY_ATTEMPTS: u32 = 40;

pub(super) const BUSY_WAIT: Duration = Duration::from_millis(50);

/// Starts `command`, trying again a few times while the program is "busy".
///
/// Linux refuses to execute a file that some process still holds open for writing. The file was
/// just written by this install, and another thread of the app that forks at that moment
/// inherits the open descriptor until its own exec closes it. The refusal ends within
/// milliseconds, so waiting a little is correct; any other error is returned at once.
pub(super) async fn spawn_retrying_busy<F, Fut>(
    command: &mut Command,
    mut wait: F,
) -> std::io::Result<tokio::process::Child>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut attempt = 1;
    loop {
        match command.spawn() {
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && attempt < BUSY_ATTEMPTS =>
            {
                attempt += 1;
                wait().await;
            }
            other => return other,
        }
    }
}

/// Runs the program once and asks for its version, under the containment a real run has. It must
/// exit successfully and name the version it was installed as (spec FR-022).
pub(super) async fn start_check(
    ctx: &InstallContext,
    executable: &Path,
    cancel: &CancellationToken,
) -> Result<(), InstallError> {
    let runtime = DelegateRuntime {
        vendor: ctx.vendor.clone(),
        executable: executable.to_path_buf(),
        home: ctx.home.clone(),
        run_root: ctx.run_root.clone(),
        containment: ctx.containment.clone(),
        record: ctx.record.clone(),
        lease: None,
        account_use: None,
        // Asked for its version only; no run of a model.
        approvals_verified: false,
    };
    let run = runtime
        .run_folder()
        .map_err(|e| io_error("create the run folder for the start check", e))?;
    let mut command = Command::new(executable);
    command
        .args(&ctx.vendor.config_args)
        .arg("--version")
        .current_dir(run.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    runtime.contain(command.as_std_mut(), &run);

    let child = match spawn_retrying_busy(&mut command, || tokio::time::sleep(BUSY_WAIT)).await {
        Ok(child) => child,
        Err(error) => {
            // Only the kind of the error is recorded: the text of an OS error carries a path.
            let kind = format!("{:?}", error.kind());
            ctx.record.append(
                "start_check_failed",
                &[
                    ("vendor", ctx.vendor.vendor.as_str()),
                    ("version", ctx.version.as_str()),
                    ("kind", kind.as_str()),
                ],
            );
            return Err(InstallError::SmokeFailed {
                reason: "start_failed",
            });
        }
    };
    let finished = tokio::select! {
        () = cancel.cancelled() => return Err(InstallError::Cancelled),
        result = tokio::time::timeout(START_CHECK_TIMEOUT, child.wait_with_output()) => result,
    };
    let output = match finished {
        Err(_) => return Err(InstallError::SmokeFailed { reason: "timeout" }),
        Ok(Err(_)) => {
            return Err(InstallError::SmokeFailed {
                reason: "start_failed",
            })
        }
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        return Err(InstallError::SmokeFailed {
            reason: "exit_status",
        });
    }
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let reports_version = said.split_whitespace().any(|part| {
        part.trim_matches(|character: char| {
            !character.is_ascii_alphanumeric() && !matches!(character, '.' | '-' | '+')
        }) == ctx.version
    });
    if reports_version {
        Ok(())
    } else {
        Err(InstallError::SmokeFailed {
            reason: "version_mismatch",
        })
    }
}
