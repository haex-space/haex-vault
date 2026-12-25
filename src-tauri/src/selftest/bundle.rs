//! The test extension of the self-test, embedded in the app (spec 111 T049, research A4): built
//! from `extensions/selftest/` and signed with a key from a public seed (ADR 0012). The page offers
//! to install it through the normal install flow; it is trusted no more than any other extension.

/// The signed bundle (`.xt`).
pub const BUNDLE: &[u8] = include_bytes!("bundle/selftest.xt");
