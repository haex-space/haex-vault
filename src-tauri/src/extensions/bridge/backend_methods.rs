//! The host methods a backend may call (spec 110, `contracts/bridge-backend.md` §2).
//!
//! A backend has no right of its own, so the list holds only methods that need no window and
//! answer for the calling extension alone: its own data (SQL through the same two checks as the
//! frame's, its key-value storage), its own log, and what it may know about itself. Whatever
//! opens a dialog or a picker, reaches the network, the file system, a shell, the mail,
//! passwords, contacts, peers or a model, or starts a backend is not in it.
//!
//! The criteria, which a new entry must meet before it is added:
//!
//! 1. it needs no window (nobody is there to answer it, or the permission prompt is the host's own);
//! 2. it answers for the calling extension only, taken from the session;
//! 3. it holds no state of the frame between calls (a backend's calls are not tied to a window);
//! 4. its permission check is the one the frame's call goes through.

/// The methods of the contract's table, by name.
pub static BACKEND_METHODS: &[&str] = &[
    "extension_database_query",
    "extension_database_execute",
    "extension_database_transaction",
    "extension_permissions_check_database",
    "extension_web_storage_get_item",
    "extension_web_storage_set_item",
    "extension_web_storage_remove_item",
    "extension_web_storage_clear",
    "extension_web_storage_keys",
    "extension_logging_write",
    "extension_logging_read",
    "extension_get_info",
    "extension_context_get",
];
