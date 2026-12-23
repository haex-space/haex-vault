//! Planning a version that is not on the list, and the way back to a tested one (spec 122, T008).

use std::fs;

use tempfile::TempDir;

use super::plan;
use crate::cli_tools::catalog::{Catalog, VendorDefinition};
use crate::cli_tools::commands::Plan;
use crate::cli_tools::install::InstallError;
use crate::cli_tools::installed::{self, InstallMarker, InstalledFile, Resolution};
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::runtime::DelegateTools;
use crate::instances::vault_paths::VaultPaths;

fn claude() -> &'static VendorDefinition {
    Catalog::shipped().vendor("claude").unwrap()
}

fn tools(data: &TempDir) -> DelegateTools {
    DelegateTools::new(VaultPaths::new(data.path()), "anna")
}

fn put(data: &TempDir, version: &str) {
    let host = PlatformKey::host().unwrap();
    let folder = VaultPaths::new(data.path())
        .cli_tool_dir("anna", "claude")
        .join(version);
    let relative = claude().executable_for(host).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(relative), b"program").unwrap();
    let sha256 = claude()
        .artifact(version, host)
        .map_or_else(|| "a".repeat(64), |artifact| artifact.sha256.clone());
    let files = vec![InstalledFile {
        path: relative.to_string(),
        size: 7,
    }];
    InstallMarker::new("claude", version, host, &sha256, 1, 7, files)
        .write(&folder)
        .unwrap();
}

#[tokio::test]
async fn an_unlisted_version_needs_the_confirmation_and_an_old_one_is_refused() {
    let data = TempDir::new().unwrap();
    let tools = tools(&data);
    let asked = plan(&tools, claude(), Some("9.9.9"), false).await;
    assert_eq!(asked.err(), Some(InstallError::UntestedNotAccepted));
    let old = plan(&tools, claude(), Some("1.0.0"), true).await;
    assert_eq!(old.err(), Some(InstallError::BelowMinimum));
}

#[tokio::test]
async fn the_tested_version_beside_an_untested_one_is_chosen_without_a_download() {
    let data = TempDir::new().unwrap();
    let tools = tools(&data);
    let tested = claude().versions[0].version.clone();
    put(&data, &tested);
    put(&data, "9.9.9");

    let planned = plan(&tools, claude(), Some(&tested), false).await;
    assert!(matches!(planned, Ok(Plan::AlreadyInstalled)));
    let vendor_dir = tools.paths().cli_tool_dir("anna", "claude");
    let used = installed::resolve(&vendor_dir, claude(), PlatformKey::host());
    let Resolution::Usable(used) = used else {
        panic!("a version is in use");
    };
    assert_eq!(used.version, tested);
}
