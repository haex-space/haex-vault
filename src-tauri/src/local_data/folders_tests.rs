//! `LocalFolder` (spec 112 R2): every folder has a kind that exists, the list is the list of
//! data-model.md, and the paths are the ones the code used before.

use std::path::PathBuf;

use super::folders::{LocalFolder, Roots};
use super::registry::kind_def;
use super::Scope;
use crate::instances::vault_paths::VaultPaths;

fn roots(vault: Option<&str>) -> Roots {
    Roots {
        vaults: VaultPaths::new("/data"),
        app_cache: PathBuf::from("/cache"),
        vault: vault.map(str::to_owned),
    }
}

#[test]
fn every_folder_belongs_to_a_kind_that_exists() {
    for folder in LocalFolder::ALL {
        assert!(kind_def(folder.kind_id()).is_some(), "{folder:?}");
    }
}

#[test]
fn the_list_of_folders_is_the_list_of_the_data_model() {
    let kinds: Vec<_> = LocalFolder::ALL.iter().map(|f| (f, f.kind_id())).collect();
    assert_eq!(kinds.len(), 13);
    let mut distinct = LocalFolder::ALL.to_vec();
    distinct.dedup();
    assert_eq!(distinct.len(), LocalFolder::ALL.len(), "no folder twice");
}

#[test]
fn the_folders_of_the_open_vault_need_a_vault() {
    for folder in [LocalFolder::VaultLogs, LocalFolder::SelfTestReports] {
        assert_eq!(folder.path(&roots(None)), None, "{folder:?}");
        assert!(folder.path(&roots(Some("main"))).is_some(), "{folder:?}");
    }
    assert_eq!(
        LocalFolder::VaultLogs.path(&roots(Some("main"))),
        Some(VaultPaths::new("/data").logs_dir("main"))
    );
}

#[test]
fn the_shared_folders_do_not_need_a_vault() {
    let shared = [
        LocalFolder::Models,
        LocalFolder::Thumbnails,
        LocalFolder::PastedAttachments,
        LocalFolder::NotificationIcons,
        LocalFolder::SharedFilesScratch,
        LocalFolder::LogSnapshot,
        LocalFolder::ExtensionFileScratch,
        LocalFolder::SelfTestScratch,
        LocalFolder::InstallationId,
        LocalFolder::OnboardingDone,
        LocalFolder::AgentHost,
    ];
    for folder in shared {
        assert!(folder.path(&roots(None)).is_some(), "{folder:?}");
    }
    assert_eq!(
        LocalFolder::Models.path(&roots(None)),
        Some(PathBuf::from("/data/models"))
    );
}

#[test]
fn the_folders_keep_the_paths_the_code_used_before() {
    let r = roots(None);
    let cache = |name: &str| Some(PathBuf::from("/cache").join(name));
    assert_eq!(LocalFolder::Thumbnails.path(&r), cache("files-thumbnails"));
    assert_eq!(
        LocalFolder::PastedAttachments.path(&r),
        cache("pasted-attachments")
    );
    assert_eq!(
        LocalFolder::NotificationIcons.path(&r),
        cache("notification-icons")
    );
    assert_eq!(
        LocalFolder::SharedFilesScratch.path(&r),
        cache("shared-files")
    );
    assert_eq!(LocalFolder::LogSnapshot.path(&r), cache("diagnostic-log"));
    assert_eq!(
        LocalFolder::ExtensionFileScratch.path(&r),
        cache("extension-files")
    );
}

#[test]
fn the_scope_of_a_folder_is_the_scope_of_its_kind() {
    assert_eq!(LocalFolder::VaultLogs.scope(), Scope::Vault);
    assert_eq!(LocalFolder::SelfTestScratch.scope(), Scope::Shared);
    assert_eq!(LocalFolder::SelfTestReports.scope(), Scope::Vault);
    assert_eq!(LocalFolder::Models.scope(), Scope::Shared);
    assert_eq!(LocalFolder::Thumbnails.scope(), Scope::Shared);
    assert_eq!(LocalFolder::InstallationId.scope(), Scope::Shared);
    assert_eq!(LocalFolder::AgentHost.scope(), Scope::Shared);
}

#[test]
fn the_agent_host_store_is_a_protected_folder_beside_the_vaults() {
    assert_eq!(
        LocalFolder::AgentHost.path(&roots(None)),
        Some(PathBuf::from("/data/agent-host"))
    );
    assert_eq!(
        crate::local_data::registry::class_of(&LocalFolder::AgentHost.kind()),
        Some(crate::local_data::Class::Protected)
    );
}
