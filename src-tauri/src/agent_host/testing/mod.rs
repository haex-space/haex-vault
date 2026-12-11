//! Test infrastructure of the host core: a seeded generator, a clock the test moves, a test seal
//! and an in-memory relay; a fake agent and the host side of a harness (plan.md, research R11).
//! The later slices of the host use it as well.

// Parts of it are used only by the later slices of spec 114.
#![allow(dead_code)]

pub(crate) mod controller_rig;
pub(crate) mod fake_agent;
pub(crate) mod harness;
pub(crate) mod manual_clock;
pub(crate) mod memory_blobs;
pub(crate) mod memory_relay;
pub(crate) mod rng;
mod scratch;
pub(crate) mod test_seal;

/// The scenario of quickstart.md (T066), run as `agent_host::testing::quickstart`.
#[cfg(test)]
#[path = "quickstart_tests.rs"]
mod quickstart;
