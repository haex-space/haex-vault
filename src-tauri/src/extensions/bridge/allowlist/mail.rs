//! The mail methods of the allowlist (contracts/bridge.md §Methoden): the IMAP and SMTP calls of
//! an extension, which haex-vault makes for it.

use super::super::dispatch::Method;
use crate::extensions::mail;

/// The mail methods (contracts/bridge.md §Methoden).
pub(super) static METHODS: &[Method] = &[
    Method {
        name: "extension_mail_list_mailboxes",
        handler: mail::commands::list_mailboxes,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_fetch_envelopes",
        handler: mail::commands::fetch_envelopes,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_fetch_message",
        handler: mail::commands::fetch_message,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_fetch_attachment",
        handler: mail::commands::fetch_attachment,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_set_flags",
        handler: mail::commands::set_flags,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_move_messages",
        handler: mail::commands::move_messages,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_search",
        handler: mail::commands::search,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_create_mailbox",
        handler: mail::commands::create_mailbox,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_delete_mailbox",
        handler: mail::commands::delete_mailbox,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_rename_mailbox",
        handler: mail::commands::rename_mailbox,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_delete_messages",
        handler: mail::commands::delete_messages,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_append_message",
        handler: mail::commands::append_message,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_send_message",
        handler: mail::commands::send_message,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_build_rfc822",
        handler: mail::commands::build_rfc822,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_start_watch",
        handler: mail::commands::start_watch,
        module: mail::commands::MODULE,
    },
    Method {
        name: "extension_mail_stop_watch",
        handler: mail::commands::stop_watch,
        module: mail::commands::MODULE,
    },
];
