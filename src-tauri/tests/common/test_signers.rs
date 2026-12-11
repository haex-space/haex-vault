//! A vault configuration whose test devices accept each other's changes without device lists.
//! Included with `#[path]` by the integration tests that sync two vaults made apart from each
//! other, which no link ever introduced.
//!
//! Since spec 118 every value is signed with the device key, and a device takes a change only from
//! a signer on its device lists. Two vaults opened apart know no signer of each other, so their
//! changes would wait. Here each vault signs with a member of one test registry, the way the sync
//! unit tests do (`sync/test_support.rs`). The provider of the app, `DeviceSigner`, has tests of
//! its own, and a real link is covered by `tests/sync_link.rs`.

#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, OnceLock};

use haex_crdt::{AuthorId, DatabaseConfig, SignatureProvider, TestSigner, Verdict};

use haex_lib::identity::{installation_id_path, HaexBootstrap};
use haex_lib::instances::vault_config::vault_config_with;
use haex_lib::sync::column_signer::DeviceSigner;

/// Signs and verifies with a member of [`registry`], and keeps the vault's [`DeviceSigner`]
/// alive, so the sync code still finds it (the app's provider is what holds it).
struct Provider {
    signer: TestSigner,
    _device: DeviceSigner,
}

impl SignatureProvider for Provider {
    fn sign_column(&self, preimage: &[u8]) -> haex_crdt::Result<Vec<u8>> {
        self.signer.sign_column(preimage)
    }

    fn verify_column(&self, preimage: &[u8], sig: &serde_json::Value) -> Verdict {
        self.signer.verify_column(preimage, sig)
    }

    fn author_id(&self) -> AuthorId {
        self.signer.author_id()
    }
}

/// The registry of signers every vault of one test binary shares.
fn registry() -> &'static TestSigner {
    static SIGNERS: OnceLock<TestSigner> = OnceLock::new();
    SIGNERS.get_or_init(|| TestSigner::new(&uuid::Uuid::new_v4().to_string()))
}

/// The configuration of a new vault `vault.db` in `dir`, created if missing, that trusts every
/// other vault built here.
pub fn trusting_vault_config(passphrase: &str, dir: &Path) -> DatabaseConfig {
    let bootstrap = HaexBootstrap::new(installation_id_path(dir));
    let device = bootstrap.signer();
    let mut config = vault_config_with(passphrase, &dir.join("vault.db"), bootstrap, true);
    config.signature_provider = Arc::new(Provider {
        signer: registry().member(&uuid::Uuid::new_v4().to_string()),
        _device: device,
    });
    config
}
