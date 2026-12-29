//! The bounds one backend call of an extension gets on this device (spec 129, research R1 to R3).

use std::ops::RangeInclusive;
use std::time::Duration;

use super::limits::{QueueBounds, RunBounds, FUEL_PER_SECOND};
use crate::extensions::bundle::manifest::BackendResources;

/// The run times a request and a user's own value may have, in milliseconds.
pub const WALL_CLOCK_MS: RangeInclusive<u64> = 1_000..=3_600_000;

/// The smallest memory a user may set.
pub const MIN_MEMORY_MIB: u64 = 16;

pub const MIB: u64 = 1024 * 1024;

/// The most memory one call may hold on a device with `total_ram_bytes` (0: unknown).
///
/// Half of the device's memory is for all backends together, shared by the calls that may run at
/// once; never below the default and never above what a 32-bit component can address.
pub fn memory_ceiling(total_ram_bytes: u64) -> u64 {
    let share = total_ram_bytes / 2 / QueueBounds::DEFAULT.running_device as u64;
    share.clamp(RunBounds::DEFAULT.memory_bytes as u64, 4096 * MIB)
}

/// The device's total memory, read once per process.
pub fn device_total_ram() -> u64 {
    static TOTAL: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *TOTAL.get_or_init(crate::hardware::total_ram_bytes)
}

/// The bounds of a call: each value is the user's own of this device, else the confirmed request,
/// else the default. The memory is capped by the ceiling of this device.
pub fn resolve_bounds(
    own: BackendResources,
    confirmed: BackendResources,
    total_ram_bytes: u64,
) -> RunBounds {
    // An own value out of range hides the request: the default applies (FR-009).
    let wall_clock = own
        .wall_clock_ms
        .or(confirmed.wall_clock_ms)
        .filter(|ms| WALL_CLOCK_MS.contains(ms))
        .map_or(RunBounds::DEFAULT.wall_clock, Duration::from_millis);
    let memory = match own.memory_mib {
        Some(mib) => Some(mib).filter(|mib| *mib >= MIN_MEMORY_MIB),
        None => confirmed.memory_mib.filter(|mib| *mib > 0),
    };
    let memory = memory
        .map_or(RunBounds::DEFAULT.memory_bytes as u64, |mib| {
            mib.saturating_mul(MIB)
        })
        .min(memory_ceiling(total_ram_bytes));
    RunBounds {
        wall_clock,
        memory_bytes: usize::try_from(memory).unwrap_or(usize::MAX),
        fuel: FUEL_PER_SECOND / 1_000 * wall_clock.as_millis() as u64,
        ..RunBounds::DEFAULT
    }
}

#[cfg(test)]
#[path = "effective_tests.rs"]
mod tests;
