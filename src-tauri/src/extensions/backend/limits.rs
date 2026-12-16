//! The bounds of a backend invocation (spec 110, research R5).
//!
//! Two small structs, each with a `DEFAULT`. Phase 1 has no stored or per-device value: the
//! user's value per extension arrives in phase 2 as fields of `ExtensionLimits`
//! (`registry/limits.rs`) and `sql::exec::Limits`, and a `RunBounds` is then built from them,
//! capped by the device ceiling and the pool. Every function that enforces a bound takes the
//! struct, so a test passes short ones.

use std::time::Duration;

/// What one invocation may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunBounds {
    /// Wall clock of the whole call: the wait in the queue and the run. Time spent on a
    /// permission prompt is not counted, because the prompt ends the call (research R7).
    pub wall_clock: Duration,
    /// The most memory the guest's instance may hold.
    pub memory_bytes: usize,
    /// CPU, as wasmtime fuel.
    pub fuel: u64,
    /// Fuel one host call costs on top of what the guest burns, so a loop of cheap host calls
    /// ends too.
    pub host_call_fuel: u64,
    /// The serialized payload of a call.
    pub max_payload: usize,
    /// The serialized result of a call.
    pub max_result: usize,
    /// The size of the component file.
    pub max_component: usize,
    /// The longest one host call may wait for the user (a dialog, a picker). That wait does not
    /// count against `wall_clock` (spec 110, FR-028).
    pub user_wait: Duration,
}

impl RunBounds {
    pub const DEFAULT: Self = Self {
        wall_clock: Duration::from_secs(10),
        memory_bytes: 64 * 1024 * 1024,
        fuel: 10_000_000_000,
        host_call_fuel: 10_000,
        max_payload: 4 * 1024 * 1024,
        max_result: 4 * 1024 * 1024,
        max_component: 25 * 1024 * 1024,
        user_wait: Duration::from_secs(300),
    };
}

/// How many invocations may run and wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueBounds {
    pub running_device: usize,
    pub running_per_extension: usize,
    pub waiting_device: usize,
    pub waiting_per_extension: usize,
}

impl QueueBounds {
    pub const DEFAULT: Self = Self {
        running_device: 4,
        running_per_extension: 2,
        waiting_device: 32,
        waiting_per_extension: 4,
    };
}
