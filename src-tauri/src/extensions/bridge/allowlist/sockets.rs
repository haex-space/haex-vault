//! The WebSocket methods of the allowlist (spec 123, `contracts/bridge-methods.md`).

use super::super::dispatch::Method;
use crate::extensions::sockets::methods;

/// The WebSocket methods, none of them for a backend (`backend_methods.rs`).
pub(super) static METHODS: &[Method] = &[
    Method {
        name: "extension_web_socket_open",
        handler: methods::open,
        module: methods::MODULE,
    },
    Method {
        name: "extension_web_socket_send",
        handler: methods::send,
        module: methods::MODULE,
    },
    Method {
        name: "extension_web_socket_ack",
        handler: methods::ack,
        module: methods::MODULE,
    },
    Method {
        name: "extension_web_socket_close",
        handler: methods::close,
        module: methods::MODULE,
    },
];
