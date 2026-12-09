//! The message history (spec 117): every toast shown while a vault is unlocked, kept on this device,
//! and read together with the lines of the diagnostic log (spec 098) and the extension logs (spec 017
//! US5) on the settings page "Meldungen".
//!
//! Toasts go into `haex_message_history_no_sync`, a table of the vault that does not sync (FR-003):
//! a toast text can hold vault content, which the plain log file must not (098 FR-009). A toast is
//! written only with the session token of the unlocked vault (research R3), so nothing is kept before
//! the unlock (FR-002) and a toast of a closing vault never lands in the next one. Each row carries
//! `vault_device_uuid` and only this device's rows are listed. The log lines and the extension entries
//! are read where they are kept, never copied (FR-004). The rows are bounded to 30 days and the newest
//! 500 of this device (FR-008).

pub mod commands;
pub mod merge;
pub mod notify;
pub mod session;
pub mod sources;
pub mod store;
pub mod types;
