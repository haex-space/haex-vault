//! Bounds on every host call of a backend (spec 110, FR-026, FR-028, research R12 and R13).
//!
//! Bridge handlers are plain blocking functions: they wait for the network, a mail server, a
//! person. A backend's `host.call` goes through this runner, which keeps the invocation in
//! control without changing a handler:
//!
//! - **Inline** methods (the database, key-value, log and context methods) run on the
//!   invocation's thread. They are local and bounded, and the database honours the deadline.
//! - **Every other method** runs on a worker thread with a clone of the call context. The
//!   invocation's thread waits for the result in short steps and leaves the wait when the
//!   deadline has passed, the invocation was cancelled, or the frame was closed.
//!   - A **short local** method is awaited to its end even then, so a write that was in flight
//!     lands before an update, a disable or a removal applies. New work is refused at the entry
//!     of the runner as soon as the invocation is cancelled.
//!   - A **long** method (an outside party, a person) is abandoned: its thread cannot be killed,
//!     it ends by its own bound and its result is dropped. If it registered something for the
//!     extension after the extension was changed, that is ended again.
//! - A wait for the user inside a worker (`blocking::user_wait`) does not count against the
//!   clock; it has its own bound, [`RunBounds::user_wait`](super::limits::RunBounds).
//!
//! A method that is in neither list is **long**, so a method added to the bridge is bounded from
//! the day it exists. A test pins the two lists.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use serde_json::Value;

use super::clock::InvocationClock;
use super::error::InvocationError;
use crate::extensions::bridge::blocking::WaitScope;
use crate::extensions::bridge::dispatch::CallContext;
use crate::extensions::error::BridgeError;
use crate::extensions::registry::lifecycle::end_running;

/// How often the invocation's thread looks at the clock, the cancel flag and the frame: one
/// epoch tick.
const POLL: Duration = Duration::from_millis(10);

/// How a host call is bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Inline,
    ShortLocal,
    Long,
}

/// The methods that run on the invocation's own thread: local and bounded.
pub static INLINE: &[&str] = &[
    "extension_database_query",
    "extension_database_execute",
    "extension_database_transaction",
    "extension_database_register_migrations",
    "extension_permissions_check_database",
    "extension_web_storage_get_item",
    "extension_web_storage_set_item",
    "extension_web_storage_remove_item",
    "extension_web_storage_clear",
    "extension_web_storage_keys",
    "extension_logging_write",
    "extension_logging_read",
    "extension_context_get",
];

/// Local operations that end by their nature (a file, a password, a process start, a queue
/// entry): awaited to their end. Everything else that is not inline is [`Kind::Long`].
pub static SHORT_LOCAL: &[&str] = &[
    "extension_get_info",
    "extension_opener_take",
    "extension_header_set",
    "extension_tab_attention",
    "extension_notifications_show",
    "extension_notifications_dismiss",
    "extension_permissions_check_filesystem",
    "extension_permissions_check_web",
    "extension_filesystem_read_file",
    "extension_filesystem_write_file",
    "extension_filesystem_read_dir",
    "extension_filesystem_mkdir",
    "extension_filesystem_remove",
    "extension_filesystem_exists",
    "extension_filesystem_stat",
    "extension_filesystem_rename",
    "extension_filesystem_copy",
    "extension_filesystem_known_paths",
    "extension_filesystem_open_stream",
    "extension_filesystem_close_stream",
    "extension_filesystem_watch",
    "extension_filesystem_unwatch",
    "extension_filesystem_is_watching",
    "extension_contacts_list",
    "extension_contacts_read",
    "extension_contacts_search",
    "extension_contacts_photo",
    "extension_password_list",
    "extension_password_read",
    "extension_password_create",
    "extension_password_update",
    "extension_password_delete",
    "extension_shell_list_available",
    "extension_shell_create",
    "extension_shell_write",
    "extension_shell_ack",
    "extension_shell_resize",
    "extension_shell_close",
    "extension_model_job_start",
    "extension_model_job_cancel",
    "extension_model_list",
    "extension_model_access_request",
    "extension_model_settings_open",
    "extension_peers_lobby_open",
    "extension_peers_lobby_close",
    "extension_peers_invite",
    "extension_peers_invite_cancel",
    "extension_peers_remove",
    "extension_peers_send",
    "extension_peers_close",
    "extension_mail_build_rfc822",
    "extension_mail_start_watch",
    "extension_mail_stop_watch",
    "extension_web_open",
    "extension_remote_storage_list_backends",
];

/// How `method` is bounded.
pub fn kind(method: &str) -> Kind {
    if INLINE.contains(&method) {
        Kind::Inline
    } else if SHORT_LOCAL.contains(&method) {
        Kind::ShortLocal
    } else {
        Kind::Long
    }
}

/// The function that runs one host call. The runner takes it as a parameter so a test can pass
/// one that stalls; the backend passes `call_as_backend`.
pub type RunMethod = dyn Fn(&CallContext, &str, &Value) -> Result<Value, BridgeError> + Send + Sync;

/// What ends the resources of an extension again when an abandoned call finished after the
/// extension's change: the registry's `end_running`, or a counter in a test.
pub type EndLate = dyn Fn(&CallContext) + Send + Sync;

/// The `EndLate` of the app.
pub fn end_registered(ctx: &CallContext) {
    end_running(&ctx.host, ctx.session.extension_id);
}

/// The host calls of one invocation.
pub struct HostRunner {
    ctx: CallContext,
    clock: Arc<InvocationClock>,
    cancel: Arc<AtomicBool>,
    user_wait: Duration,
    run: Arc<RunMethod>,
    end_late: Arc<EndLate>,
}

impl HostRunner {
    pub fn new(
        ctx: &CallContext,
        clock: Arc<InvocationClock>,
        cancel: Arc<AtomicBool>,
        user_wait: Duration,
        run: Arc<RunMethod>,
        end_late: Arc<EndLate>,
    ) -> Self {
        Self {
            ctx: ctx.clone(),
            clock,
            cancel,
            user_wait,
            run,
            end_late,
        }
    }

    /// Runs `method` as its kind says. A cancelled invocation takes no new call.
    pub fn call(&self, method: &str, params: &Value) -> Result<Value, BridgeError> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(InvocationError::Cancelled.into_bridge());
        }
        match kind(method) {
            Kind::Inline => (self.run)(&self.ctx, method, params),
            kind => self.on_worker(kind, method, params),
        }
    }

    fn on_worker(&self, kind: Kind, method: &str, params: &Value) -> Result<Value, BridgeError> {
        let (sender, receiver) = mpsc::channel();
        let scope = WaitScope::new(Arc::clone(&self.cancel));
        let abandoned = Arc::new(AtomicBool::new(false));
        let work = {
            let (ctx, run, scope) = (self.ctx.clone(), Arc::clone(&self.run), Arc::clone(&scope));
            let end_late = Arc::clone(&self.end_late);
            let (method, params) = (method.to_owned(), params.clone());
            let (cancel, abandoned) = (Arc::clone(&self.cancel), Arc::clone(&abandoned));
            move || {
                let _scope = scope.enter();
                let result = run(&ctx, &method, &params);
                // Whatever this call registered for an extension that was changed meanwhile
                // ends again; the invocation has stopped waiting, so nobody else would.
                if abandoned.load(Ordering::Acquire) && cancel.load(Ordering::Acquire) {
                    end_late(&ctx);
                }
                // The context, and the vault handle in it, is released before the result is
                // reported, so a drain that waits for the invocation does not wait for this.
                drop(ctx);
                let _ = sender.send(result);
            }
        };
        tauri::async_runtime::spawn_blocking(work);

        loop {
            match receiver.recv_timeout(POLL) {
                Ok(result) => {
                    self.move_clock(&scope);
                    return self.settled(result);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(
                        InvocationError::BackendFailure("a host call stopped".to_owned())
                            .into_bridge(),
                    );
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            // Read before the time of the waits is taken: a wait that ends in between has been
            // recorded by the time it is added.
            let waiting_since = scope.waiting_since();
            self.move_clock(&scope);
            let Some(reason) = self.stop_reason(&scope, waiting_since) else {
                continue;
            };
            if kind == Kind::ShortLocal {
                // Brought to its end, so a change of the extension never overtakes it. Its
                // result stands; the invocation ends by the rule of `invoke::run` afterwards.
                let result = receiver.recv();
                self.move_clock(&scope);
                return match result {
                    Ok(result) => self.settled(result),
                    Err(_) => Err(reason.into_bridge()),
                };
            }
            abandoned.store(true, Ordering::Release);
            return Err(reason.into_bridge());
        }
    }

    /// What a finished call answers: once the frame is closed the invocation is over (FR-029), so
    /// an answer that raced with the close (a dialog the close answered with "no") is not passed
    /// on as if the frame had given it.
    fn settled(&self, result: Result<Value, BridgeError>) -> Result<Value, BridgeError> {
        if self.ctx.session.is_open() {
            result
        } else {
            Err(InvocationError::Cancelled.into_bridge())
        }
    }

    /// Gives the invocation the time its host calls spent waiting for the user.
    fn move_clock(&self, scope: &WaitScope) {
        self.clock.extend(scope.take_recorded());
    }

    /// Why the wait for the worker ends now, if it does.
    fn stop_reason(
        &self,
        scope: &WaitScope,
        waiting_since: Option<std::time::Instant>,
    ) -> Option<InvocationError> {
        if scope.cancelled() || !self.ctx.session.is_open() {
            return Some(InvocationError::Cancelled);
        }
        match waiting_since {
            // The clock stands still for the user; the wait has a bound of its own.
            Some(since) if since.elapsed() >= self.user_wait => Some(InvocationError::Timeout),
            Some(_) => None,
            None if self.clock.expired() => Some(InvocationError::Timeout),
            None => None,
        }
    }
}

#[cfg(test)]
#[path = "host_runner_tests.rs"]
mod host_runner_tests;
