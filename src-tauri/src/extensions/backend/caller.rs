//! What a backend's `Store` holds: the bridge a `host.call` goes through and the limiter that
//! keeps the guest's memory under its bound (spec 110).

use std::sync::Arc;

use wasmtime::ResourceLimiter;

use super::clock::InvocationClock;
use super::limits::RunBounds;
use crate::extensions::error::Asks;

/// Where a `host.call` of the guest goes: the dispatch of the frame's own session
/// (`host_call.rs`). A trait so the runtime does not need a session to be tested.
pub trait HostBridge: Send {
    /// `Ok` is the result as JSON text, `Err` the bridge error as JSON text.
    fn call(&mut self, method: &str, params: &str) -> Result<String, String>;

    /// What the question of the first refusal, when that was a prompt, names instead of its
    /// `details.target` ([`Asks`]). The error text above leaves it out on purpose: the guest must
    /// not learn where a program lies or whether a name is on `PATH`. The invocation hands it to
    /// the prompt it ends with, so the user is asked what a frame's own call would have asked.
    fn take_prompt_asks(&mut self) -> Option<Box<Asks>> {
        None
    }
}

/// Keeps the memory of the instance under `max_memory`. A refused growth is remembered, because
/// a guest that then traps (or returns) has still run into the bound, and the caller is told
/// `out_of_memory`, not "the backend stopped".
pub struct MemoryLimiter {
    max_memory: usize,
    allocated_memory: usize,
    failed_growth_rollback: Option<usize>,
    refused: bool,
}

/// How many core instances, memories and tables one component may create. A component made with
/// `wasm-tools component new` has a few core instances; these are bounds against abuse, not
/// tuning values.
const MAX_INSTANCES: usize = 32;
const MAX_MEMORIES: usize = 8;
const MAX_TABLES: usize = 16;
const MAX_TABLE_ELEMENTS: usize = 100_000;

impl MemoryLimiter {
    pub fn new(max_memory: usize) -> Self {
        Self {
            max_memory,
            allocated_memory: 0,
            failed_growth_rollback: None,
            refused: false,
        }
    }

    pub fn refused(&self) -> bool {
        self.refused
    }
}

impl ResourceLimiter for MemoryLimiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        // A request beyond the memory's own declared maximum will fail in Wasmtime anyway. Do
        // not charge it here: `memory_grow_failed` also runs for that case.
        if maximum.is_some_and(|maximum| desired > maximum) {
            self.failed_growth_rollback = None;
            return Ok(true);
        }
        let total = self
            .allocated_memory
            .saturating_sub(current)
            .checked_add(desired);
        if total.is_none_or(|total| total > self.max_memory) {
            self.refused = true;
            return Err(wasmtime::Error::new(MemoryLimitRefused));
        }
        self.failed_growth_rollback = Some(self.allocated_memory);
        self.allocated_memory = total.expect("the checked total is present");
        Ok(true)
    }

    fn memory_grow_failed(&mut self, _error: wasmtime::Error) -> wasmtime::Result<()> {
        if let Some(previous) = self.failed_growth_rollback.take() {
            self.allocated_memory = previous;
        }
        Ok(())
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= MAX_TABLE_ELEMENTS)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }
}

#[derive(Debug)]
struct MemoryLimitRefused;

impl std::fmt::Display for MemoryLimitRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the backend exceeded its memory limit")
    }
}

impl std::error::Error for MemoryLimitRefused {}

/// The first host call of an invocation that was refused or that raised the permission prompt.
/// When the invocation then ends in an error of any kind, the caller gets this one instead of the
/// component's (spec 110, research R7): the SDK repeats the whole call after the user answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: u16,
    pub message: String,
    pub details: Option<serde_json::Value>,
}

/// `PermissionDenied` and `PermissionPromptRequired` of the bridge.
const DENIED: u16 = 1002;
const PROMPT: u16 = 1004;

/// The data of a backend's `Store`.
pub struct Caller {
    pub limiter: MemoryLimiter,
    pub bridge: Box<dyn HostBridge>,
    /// When the whole call must be over, queue time included.
    pub clock: Arc<InvocationClock>,
    /// Fuel one host call costs on top of what the guest burns.
    pub host_call_fuel: u64,
    /// The first refusal or prompt a host call answered with.
    pub refusal: Option<Refusal>,
}

impl Caller {
    pub fn new(
        bounds: &RunBounds,
        clock: Arc<InvocationClock>,
        bridge: Box<dyn HostBridge>,
    ) -> Self {
        Self {
            limiter: MemoryLimiter::new(bounds.memory_bytes),
            bridge,
            clock,
            host_call_fuel: bounds.host_call_fuel,
            refusal: None,
        }
    }

    /// Remember an error answer of a host call when it is a denial or a prompt and none is
    /// remembered yet. `error_json` is what the bridge answered, `{code, message, details?}`.
    pub fn note_error(&mut self, error_json: &str) {
        if self.refusal.is_some() {
            return;
        }
        let Ok(serde_json::Value::Object(mut error)) = serde_json::from_str(error_json) else {
            return;
        };
        let code = error.get("code").and_then(serde_json::Value::as_u64);
        if !matches!(code, Some(c) if c == u64::from(DENIED) || c == u64::from(PROMPT)) {
            return;
        }
        self.refusal = Some(Refusal {
            code: code.map_or(DENIED, |c| c as u16),
            message: error
                .remove("message")
                .and_then(|m| m.as_str().map(str::to_owned))
                .unwrap_or_default(),
            details: error.remove("details"),
        });
    }
}
