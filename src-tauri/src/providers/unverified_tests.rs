//! A vendor whose approvals are not verified is held back only where its profile asks (spec 122
//! FR-010).

use uuid::Uuid;

use super::unverified::asking_among;
use crate::agent_profiles::test_support::vault;
use crate::agent_profiles::{store, Subject};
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
