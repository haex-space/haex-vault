//! The storage methods of the allowlist (contracts/bridge.md §Methoden): remote storages, their
//! management and proposals, and encrypted folders.

use super::super::dispatch::Method;
use crate::extensions::{
    encrypted_folder, remote_storage, remote_storage_manage, remote_storage_propose,
};

/// The storage methods (contracts/bridge.md §Methoden).
pub(super) static METHODS: &[Method] = &[
    Method {
        name: "extension_remote_storage_list_backends",
        handler: remote_storage::list_backends,
        module: remote_storage::MODULE,
    },
    Method {
        name: "extension_remote_storage_add_backend",
        handler: remote_storage_propose::add_backend,
        module: remote_storage_propose::MODULE,
    },
    Method {
        name: "extension_remote_storage_update_backend",
        handler: remote_storage_manage::update_backend,
        module: remote_storage_manage::MODULE,
    },
    Method {
        name: "extension_remote_storage_remove_backend",
        handler: remote_storage_manage::remove_backend,
        module: remote_storage_manage::MODULE,
    },
    Method {
        name: "extension_remote_storage_test_backend",
        handler: remote_storage_manage::test_backend,
        module: remote_storage_manage::MODULE,
    },
    Method {
        name: "extension_remote_storage_upload",
        handler: remote_storage::upload,
        module: remote_storage::MODULE,
    },
    Method {
        name: "extension_remote_storage_download",
        handler: remote_storage::download,
        module: remote_storage::MODULE,
    },
    Method {
        name: "extension_remote_storage_list",
        handler: remote_storage::list,
        module: remote_storage::MODULE,
    },
    Method {
        name: "extension_remote_storage_delete",
        handler: remote_storage::delete,
        module: remote_storage::MODULE,
    },
    Method {
        name: "extension_encrypted_folder_choose",
        handler: encrypted_folder::choose,
        module: encrypted_folder::MODULE,
    },
    Method {
        name: "extension_encrypted_folder_list",
        handler: encrypted_folder::list,
        module: encrypted_folder::MODULE,
    },
    Method {
        name: "extension_encrypted_folder_download",
        handler: encrypted_folder::download,
        module: encrypted_folder::MODULE,
    },
    Method {
        name: "extension_encrypted_folder_upload",
        handler: encrypted_folder::upload,
        module: encrypted_folder::MODULE,
    },
    Method {
        name: "extension_encrypted_folder_delete",
        handler: encrypted_folder::delete,
        module: encrypted_folder::MODULE,
    },
];
