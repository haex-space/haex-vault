//! The test extension of the self-test, embedded in the app (spec 111 T049, research A4): built
//! and signed in the repository haextension (`apps/haex-selftest`) with a key only the maintainers
//! hold. The page offers to install it through the normal install flow; it is trusted no more than
//! any other extension.

/// The signed bundle (`.xt`).
pub const BUNDLE: &[u8] = include_bytes!("bundle/selftest.xt");
