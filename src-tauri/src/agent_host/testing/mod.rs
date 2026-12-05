//! Test infrastructure of the host core: a seeded generator, a clock the test moves, a test seal
//! and an in-memory relay; later slices add a fake agent and a harness (plan.md, research R11).
//! The later slices of the host use it as well.

// Parts of it are used only by the later slices of spec 114.
#![allow(dead_code)]

pub(crate) mod manual_clock;
pub(crate) mod memory_relay;
pub(crate) mod rng;
pub(crate) mod test_seal;
