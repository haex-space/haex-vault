//! A vendor whose approvals are not verified is held back only where its profile asks (spec 122
//! FR-010).

use std::fs;

use tempfile::TempDir;
use uuid::Uuid;

use super::unverified::{asking_among, held_back};
use crate::agent_profiles::test_support::vault;
use crate::agent_profiles::{store, Subject};
use crate::cli_tools::catalog::Catalog;
use crate::cli_tools::installed::{InstallMarker, InstalledFile};
use crate::cli_tools::platform::PlatformKey;
use crate::cli_tools::runtime::DelegateTools;
use crate::instances::vault_paths::VaultPaths;
use crate::mcp_server::grants::{DelegateRights, Rights};
use crate::storage::providers::{insert_provider, Provider, ProviderCapability, ProviderKind};

#[tokio::test]
async fn the_vendor_is_named_only_while_the_profile_of_its_provider_asks() {
    let v = vault();
    let claude = Uuid::new_v4();
    let asking = |v: &crate::agent_profiles::test_support::Vault| {
        let db = v.db.clone();
        async move {
            db.read(|q| asking_among(q, &["claude"]))
                .await
                .expect("read")
        }
    };
    assert!(
        asking(&v).await.is_empty(),
        "without a provider Standard decides, which runs its tools without asking"
    );

    let profile = Uuid::new_v4();
    v.db.write(move |tx| {
        insert_provider(
            tx,
            &Provider {
                id: claude,
                kind: ProviderKind::CliDelegate,
                adapter: Some("claude".to_string()),
                name: "Claude".to_string(),
                base_url: None,
                credentials: None,
                created_at: 0,
                capability: ProviderCapability::Chat,
                enabled: true,
                display_name: None,
            },
        )?;
        store::create_profile(tx, profile, "Streng")?;
        let asks = Rights {
            delegate: Some(DelegateRights::asking()),
            ..Rights::default()
        };
        store::set_rights(tx, profile, &asks)?;
        store::set_membership(tx, &Subject::Provider(claude), profile)
    })
    .await
    .expect("set up");

    assert_eq!(asking(&v).await, ["claude"]);
}

#[test]
fn an_untested_codex_is_held_back() {
    let data = TempDir::new().unwrap();
    let paths = VaultPaths::new(data.path());
    let tools = DelegateTools::new(VaultPaths::new(data.path()), "anna");
    let host = PlatformKey::host().unwrap();
    let relative = Catalog::active()
        .vendor("codex")
        .unwrap()
        .executable_for(host)
        .unwrap();
    assert!(
        !held_back(&tools).contains(&"codex"),
        "nothing is installed"
    );

    let folder = paths.cli_tool_dir("anna", "codex").join("9.9.9");
    let program = folder.join(relative);
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(program, b"program").unwrap();
    let files = vec![InstalledFile {
        path: relative.replace('\\', "/"),
        size: 7,
    }];
    InstallMarker::new("codex", "9.9.9", host, &"a".repeat(64), 1, 7, files)
        .write(&folder)
        .unwrap();

    assert!(held_back(&tools).contains(&"codex"));
}
