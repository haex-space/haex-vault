//! A temporary vault and helpers shared by the tests of agent profiles.

use std::sync::Arc;

use uuid::Uuid;

use crate::identity::{installation_id_path, read_or_mint_installation_uuid};
use crate::mcp_server::registry::{hash, register, AgentKind, Credential, NewAgent, Transport};
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::storage::models::{IntegrityStatus, ModelRow, SourceKind};
use crate::storage::providers::{Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::{VaultDb, VaultGate};

pub struct Vault {
    _dir: tempfile::TempDir,
    pub db: VaultDb,
    pub device: Uuid,
}

pub fn vault() -> Vault {
    let (dir, database) = open_test_vault();
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(dir.path())).expect("installation");
    let device = crate::storage::query::read(&database, |q| {
        known_devices::get_vault_device_uuid(q, installation)
    })
    .expect("read")
    .expect("this device");
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("a vault handle");
    Vault {
        _dir: dir,
        db,
        device,
    }
}

/// An agent of this vault in "Standard"; no profile row is needed for that.
pub async fn registered(v: &Vault, name: &str) -> Uuid {
    let device = v.device;
    let new = NewAgent {
        kind: AgentKind::External,
        slug: name.to_owned(),
        client_name: name.to_owned(),
        client_version: None,
        transport: Transport::Ipc,
    };
    let digest = hash(Credential::generate().expect("random").as_str());
    v.db.write(move |tx| register(tx, device, &new, &digest, super::STANDARD_PROFILE_ID, 1_000))
        .await
        .expect("registered")
        .id
}

/// Edits the rights of "Standard", where the chat's agent outside a turn is judged, as the user
/// would in the profile.
pub fn edit_standard(
    db: &VaultDb,
    change: impl FnOnce(&mut crate::mcp_server::grants::Rights) + Send + 'static,
) {
    db.write_blocking(move |tx| {
        let mut rights = super::resolve::standard_rights(tx)?;
        change(&mut rights);
        super::store::set_rights(tx, super::STANDARD_PROFILE_ID, &rights)
    })
    .expect("rights of Standard");
}

/// A provider of an API with chat models.
pub fn api_provider(id: Uuid, name: &str) -> Provider {
    Provider {
        id,
        kind: ProviderKind::ApiKey,
        adapter: Some("openai".to_owned()),
        name: name.to_owned(),
        base_url: None,
        credentials: Some(vec![1]),
        created_at: 1,
        capability: ProviderCapability::Chat,
        enabled: true,
        display_name: None,
    }
}

/// A model of `provider`, with the id the pages use (`<provider>:<remote>`).
pub fn model_of(provider: Uuid, remote: &str) -> ModelRow {
    ModelRow {
        id: format!("{provider}:{remote}"),
        provider_id: provider,
        name: remote.to_owned(),
        context_window: None,
        fetched_at: Some(1),
        tokenizer_repo: None,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        file_sha256: None,
        integrity_status: IntegrityStatus::Unknown,
        source_kind: SourceKind::Catalog,
        capabilities: None,
    }
}

/// An API provider with one model per name in `remotes`; returns the provider and the model ids.
pub async fn provider_with_models(v: &Vault, name: &str, remotes: &[&str]) -> (Uuid, Vec<String>) {
    let id = Uuid::new_v4();
    let (name, remotes) = (
        name.to_owned(),
        remotes.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>(),
    );
    let ids = remotes.iter().map(|r| format!("{id}:{r}")).collect();
    v.db.write(move |tx| {
        crate::storage::providers::insert_provider(tx, &api_provider(id, &name))?;
        for remote in &remotes {
            crate::storage::models::upsert_model(tx, &model_of(id, remote))?;
        }
        Ok(())
    })
    .await
    .expect("a provider with models");
    (id, ids)
}
