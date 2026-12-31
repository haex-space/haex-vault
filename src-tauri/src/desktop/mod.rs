//! Desktop control for agents: seeing the screen and operating pointer and keyboard (spec 126).
//!
//! The gate keeps what an agent clicks in haex-vault's window away from everything that only the
//! user may decide. So far an agent can only look at the screen (`look/`): it never sends input,
//! so nothing closes the gate yet.

pub mod commands;
pub mod control;
pub mod gate;
mod gate_lists;
#[cfg(all(
    feature = "desktop-control",
    not(any(target_os = "android", target_os = "ios"))
))]
pub mod look;

/// Whether this build on this device can show the screen to an agent (FR-021): built in, and the
/// system has a way to it.
pub fn available() -> bool {
    #[cfg(all(
        feature = "desktop-control",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    return haex_desktop_control::system().is_ok();
    #[cfg(not(all(
        feature = "desktop-control",
        not(any(target_os = "android", target_os = "ios"))
    )))]
    false
}
