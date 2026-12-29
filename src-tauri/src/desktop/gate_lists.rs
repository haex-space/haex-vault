//! Which commands of the window run while an agent has pointer and keyboard (spec 126
//! `contracts/input-gate.md`). Whatever is on no list is refused, so forgetting a command here is
//! a refusal in the log and never a hole.
//!
//! Never on a list: answers to consent questions, protected settings and unlocking.

use super::gate::Area;
use crate::chat::tools::action_tool::ActionEffect::{Read, Write};

/// What the window sends by itself, or what only ends something.
pub(super) const ALWAYS: &[&str] = &[
    "active_instance_name",
    "close_instance",
    "desktop_session_state",
    "desktop_session_stop",
    "device_insets",
    "diagnostic_log_ui_message",
    "platform_capabilities",
    "wm_session_load",
    "wm_session_restore_get",
    "wm_session_save",
];

/// Commands of an area an agent profile can open.
pub(super) const BY_RIGHT: &[(&str, Area)] = &[
    ("abort_current_generation", Area("chat.write", Write)),
    ("abort_turn_by_id", Area("chat.write", Write)),
    ("chat_search", Area("chat.read", Read)),
    ("create_thread", Area("chat.write", Write)),
    ("delete_thread", Area("chat.write", Write)),
    ("list_messages", Area("chat.read", Read)),
    ("list_threads", Area("chat.read", Read)),
    ("passwords_copy_field", Area("passwords.secret", Read)),
    ("passwords_get_item", Area("passwords.read", Read)),
    ("passwords_load_overview", Area("passwords.read", Read)),
    ("passwords_reveal", Area("passwords.secret", Read)),
    ("passwords_totp_code", Area("passwords.secret", Read)),
    ("rename_thread", Area("chat.write", Write)),
];
