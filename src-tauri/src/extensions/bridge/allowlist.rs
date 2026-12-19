//! The allowlist of bridge methods (contracts/bridge.md §Methoden): every method an extension frame
//! can call, with its handler. [`super::dispatch::call`] runs nothing else. The table is one per
//! area: the methods of the host and of most areas here, mail and storage in their own files.

use super::dispatch::Method;
use super::{database, header, methods, model_jobs, openers, permissions};
use crate::extensions::{
    backend, contacts, fs, kv, logs, notifications, passwords, peers, shell, web,
};

mod mail;
mod sockets;
mod storage;

/// Every method an extension frame can call, the tables of all areas in turn.
pub fn all_methods() -> impl Iterator<Item = &'static Method> {
    CORE.iter()
        .chain(mail::METHODS)
        .chain(sockets::METHODS)
        .chain(storage::METHODS)
}

/// The methods of the host and of the areas without a table of their own.
///
/// A backend may call every method in these tables (`backend_methods.rs`), so each new method
/// meets this checklist (spec 110, `contracts/bridge-backend.md` §2):
///
/// 1. What happens if it is called twice in a row from a clean state? A backend call that needs a
///    permission ends with 1004, the prompt is raised after the invocation and the SDK repeats the
///    call, so work before the first request that may prompt happens again.
/// 2. Can it block, and on what? Then it is not inline in `backend/host_runner.rs`, and its wait
///    has a bound of its own. A method in neither list there is bounded as a long call.
/// 3. Does it wait for the user? Then it waits through `blocking::user_wait` (or `recv_answer`).
/// 4. Does it start something that outlives the call? Then the extension owns it, and the
///    existing end conditions (the frame's close, a change of the extension, the vault's close)
///    must reach it.
static CORE: &[Method] = &[
    Method {
        name: "extension_backend_call",
        handler: backend::call,
        module: backend::MODULE,
    },
    Method {
        name: "extension_model_job_start",
        handler: model_jobs::start,
        module: model_jobs::MODULE,
    },
    Method {
        name: "extension_model_job_cancel",
        handler: model_jobs::cancel,
        module: model_jobs::MODULE,
    },
    Method {
        name: "extension_model_list",
        handler: model_jobs::list,
        module: model_jobs::MODULE,
    },
    Method {
        name: "extension_model_access_request",
        handler: model_jobs::access_request,
        module: model_jobs::MODULE,
    },
    Method {
        name: "extension_model_settings_open",
        handler: model_jobs::open_settings,
        module: model_jobs::MODULE,
    },
    Method {
        name: "extension_context_get",
        handler: methods::context_get,
        module: methods::MODULE,
    },
    Method {
        name: "extension_get_info",
        handler: methods::get_info,
        module: methods::MODULE,
    },
    Method {
        name: "extension_opener_take",
        handler: openers::take,
        module: openers::MODULE,
    },
    Method {
        name: "extension_header_set",
        handler: header::set,
        module: header::MODULE,
    },
    Method {
        name: "extension_tab_attention",
        handler: methods::tab_attention,
        module: methods::MODULE,
    },
    Method {
        name: "extension_dialog_confirm",
        handler: methods::dialog_confirm,
        module: methods::MODULE,
    },
    Method {
        name: "extension_database_query",
        handler: database::query,
        module: database::MODULE,
    },
    Method {
        name: "extension_database_execute",
        handler: database::execute,
        module: database::MODULE,
    },
    Method {
        name: "extension_database_transaction",
        handler: database::transaction,
        module: database::MODULE,
    },
    Method {
        name: "extension_permissions_check_database",
        handler: permissions::check_database,
        module: permissions::MODULE,
    },
    Method {
        name: "extension_database_register_migrations",
        handler: database::register_migrations,
        module: database::MODULE,
    },
    Method {
        name: "extension_web_storage_get_item",
        handler: kv::get_item,
        module: kv::MODULE,
    },
    Method {
        name: "extension_web_storage_set_item",
        handler: kv::set_item,
        module: kv::MODULE,
    },
    Method {
        name: "extension_web_storage_remove_item",
        handler: kv::remove_item,
        module: kv::MODULE,
    },
    Method {
        name: "extension_web_storage_clear",
        handler: kv::clear,
        module: kv::MODULE,
    },
    Method {
        name: "extension_web_storage_keys",
        handler: kv::keys,
        module: kv::MODULE,
    },
    Method {
        name: "extension_logging_write",
        handler: logs::write,
        module: logs::MODULE,
    },
    Method {
        name: "extension_logging_read",
        handler: logs::read_own,
        module: logs::MODULE,
    },
    Method {
        name: "extension_permissions_check_filesystem",
        handler: fs::check,
        module: fs::MODULE,
    },
    Method {
        name: "extension_filesystem_save_file",
        handler: fs::dialogs::save_file,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_save_files",
        handler: fs::dialogs::save_files,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_open_file",
        handler: fs::dialogs::open_file,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_show_image",
        handler: fs::dialogs::show_image,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_select_folder",
        handler: fs::dialogs::select_folder,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_select_file",
        handler: fs::dialogs::select_file,
        module: fs::dialogs::MODULE,
    },
    Method {
        name: "extension_filesystem_read_file",
        handler: fs::ops::read_file,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_open_stream",
        handler: fs::streams::open_stream,
        module: fs::streams::MODULE,
    },
    Method {
        name: "extension_filesystem_close_stream",
        handler: fs::streams::close_stream,
        module: fs::streams::MODULE,
    },
    Method {
        name: "extension_filesystem_write_file",
        handler: fs::ops::write_file,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_read_dir",
        handler: fs::ops::read_dir,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_mkdir",
        handler: fs::ops::mkdir,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_remove",
        handler: fs::ops::remove,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_exists",
        handler: fs::ops::exists,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_stat",
        handler: fs::ops::stat,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_rename",
        handler: fs::ops::rename,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_copy",
        handler: fs::ops::copy,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_known_paths",
        handler: fs::ops::known_paths,
        module: fs::ops::MODULE,
    },
    Method {
        name: "extension_filesystem_watch",
        handler: fs::watch::watch,
        module: fs::watch::MODULE,
    },
    Method {
        name: "extension_filesystem_unwatch",
        handler: fs::watch::unwatch,
        module: fs::watch::MODULE,
    },
    Method {
        name: "extension_filesystem_is_watching",
        handler: fs::watch::is_watching,
        module: fs::watch::MODULE,
    },
    Method {
        name: "extension_web_fetch",
        handler: web::fetch,
        module: web::MODULE,
    },
    Method {
        name: "extension_web_open",
        handler: web::open,
        module: web::MODULE,
    },
    Method {
        name: "extension_notifications_show",
        handler: notifications::show,
        module: notifications::MODULE,
    },
    Method {
        name: "extension_notifications_dismiss",
        handler: notifications::dismiss,
        module: notifications::MODULE,
    },
    Method {
        name: "extension_permissions_check_web",
        handler: web::check_web,
        module: web::MODULE,
    },
    Method {
        name: "extension_peers_invite",
        handler: peers::bridge::invite,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_invite_cancel",
        handler: peers::bridge::invite_cancel,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_lobby_open",
        handler: peers::bridge::lobby_open,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_lobby_close",
        handler: peers::bridge::lobby_close,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_join",
        handler: peers::bridge::join,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_remove",
        handler: peers::bridge::remove,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_send",
        handler: peers::bridge::send,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_peers_close",
        handler: peers::bridge::close,
        module: peers::bridge::MODULE,
    },
    Method {
        name: "extension_contacts_list",
        handler: contacts::list,
        module: contacts::MODULE,
    },
    Method {
        name: "extension_contacts_read",
        handler: contacts::read,
        module: contacts::MODULE,
    },
    Method {
        name: "extension_contacts_search",
        handler: contacts::search,
        module: contacts::MODULE,
    },
    Method {
        name: "extension_contacts_photo",
        handler: contacts::photo,
        module: contacts::MODULE,
    },
    Method {
        name: "extension_password_list",
        handler: passwords::list,
        module: passwords::MODULE,
    },
    Method {
        name: "extension_password_read",
        handler: passwords::read,
        module: passwords::MODULE,
    },
    Method {
        name: "extension_password_create",
        handler: passwords::create,
        module: passwords::MODULE,
    },
    Method {
        name: "extension_password_update",
        handler: passwords::update,
        module: passwords::MODULE,
    },
    Method {
        name: "extension_password_delete",
        handler: passwords::delete,
        module: passwords::MODULE,
    },
    Method {
        name: "extension_shell_list_available",
        handler: shell::list_available,
        module: shell::MODULE,
    },
    Method {
        name: "extension_shell_create",
        handler: shell::create,
        module: shell::MODULE,
    },
    Method {
        name: "extension_shell_write",
        handler: shell::write,
        module: shell::MODULE,
    },
    Method {
        name: "extension_shell_ack",
        handler: shell::ack,
        module: shell::MODULE,
    },
    Method {
        name: "extension_shell_resize",
        handler: shell::resize,
        module: shell::MODULE,
    },
    Method {
        name: "extension_shell_close",
        handler: shell::close,
        module: shell::MODULE,
    },
];
