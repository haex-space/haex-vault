//! Shared fixtures for the sync unit tests.

use std::path::Path;
use std::sync::Arc;

use haex_crdt::{Database, DatabaseConfig, SignatureProvider};

use crate::identity::{installation_id_path, HaexBootstrap};
use crate::instances::vault_config::vault_config_with;
use crate::sync::change::PAGE_BUDGET;
use crate::sync::column_signer::DeviceSigner;
use crate::sync::inbound::{InboundError, Inbox, Received};
use crate::sync::outbound::serve_pull_with_budget;
use crate::sync::replica::Replica;

/// A freshly migrated vault under `dir`, without the post-open sync step.
pub fn open_vault(dir: &Path) -> Database {
    open_vault_with_limit(dir, haex_crdt::MAX_CRDT_TRANSACTION_BYTES)
}

/// [`open_vault`] with a transaction size limit of `limit` bytes.
///
/// The vault signs with a member of one test registry that every test vault shares, so the test
/// devices accept each other's changes without device lists. The provider of the app,
/// [`crate::sync::column_signer::DeviceSigner`], has tests of its own.
pub fn open_vault_with_limit(dir: &Path, limit: usize) -> Database {
    open_vault_limited(dir, limit, haex_crdt::HoldLimits::default())
}

/// [`open_vault`] that holds at most `hold_limits` of changes it cannot apply yet.
pub fn open_vault_limited(
    dir: &Path,
    limit: usize,
    hold_limits: haex_crdt::HoldLimits,
) -> Database {
    let mut config = open_vault_config(dir);
    config.max_transaction_bytes = limit;
    config.hold_limits = hold_limits;
    Database::open(config).expect("open vault")
}

/// What [`open_vault`] opens the vault under `dir` with, for a test that changes a part of it.
pub fn open_vault_config(dir: &Path) -> DatabaseConfig {
    let bootstrap = HaexBootstrap::new(installation_id_path(dir));
    let device = bootstrap.signer();
    let mut config = vault_config_with(
        "sync-test-passphrase",
        &dir.join("vault.db"),
        bootstrap,
        true,
    );
    config.signature_provider = Arc::new(TestProvider {
        signer: test_signers().member(&uuid::Uuid::new_v4().to_string()),
        _device: device,
    });
    config
}

/// Signs and verifies with a member of [`test_signers`], and keeps the vault's
/// [`DeviceSigner`] alive, so the sync code still finds it through [`DeviceSigner::of`] (the
/// registry holds it weakly, and the app's provider is what holds it).
struct TestProvider {
    signer: haex_crdt::TestSigner,
    _device: DeviceSigner,
}

impl SignatureProvider for TestProvider {
    fn sign_column(&self, preimage: &[u8]) -> haex_crdt::Result<Vec<u8>> {
        self.signer.sign_column(preimage)
    }

    fn verify_column(&self, preimage: &[u8], sig: &serde_json::Value) -> haex_crdt::Verdict {
        self.signer.verify_column(preimage, sig)
    }

    fn author_id(&self) -> haex_crdt::AuthorId {
        self.signer.author_id()
    }
}

/// The registry of signers every test vault shares.
pub fn test_signers() -> &'static haex_crdt::TestSigner {
    static SIGNERS: std::sync::OnceLock<haex_crdt::TestSigner> = std::sync::OnceLock::new();
    SIGNERS.get_or_init(|| {
        let seed = uuid::Uuid::new_v4().to_string();
        haex_crdt::TestSigner::new(&seed)
    })
}

/// `change` signed by a device of the test registry, as a device that wrote it would ship it.
pub fn signed(mut change: crate::sync::change::Change) -> crate::sync::change::Change {
    let column = change.to_column().expect("a decodable change");
    let preimage = haex_crdt::column_sig_preimage(&column);
    let signature = test_signers()
        .member("foreign-test-device")
        .sign_column(&preimage)
        .expect("sign");
    change.sig = crate::sync::keys::hex(&signature);
    change
}

/// `change` signed by a device of the test registry, as a column change a peer shipped.
pub fn signed_column(mut change: haex_crdt::ColumnChange) -> haex_crdt::ColumnChange {
    let preimage = haex_crdt::column_sig_preimage(&change);
    let signature = test_signers()
        .member("foreign-test-device")
        .sign_column(&preimage)
        .expect("sign");
    change.sig = Some(serde_json::Value::String(crate::sync::keys::hex(
        &signature,
    )));
    change
}

/// A device: its own directory, vault file and installation.
pub struct Device {
    _dir: tempfile::TempDir,
    pub replica: Arc<Replica>,
    database: Arc<Database>,
}

impl Device {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = Arc::new(open_vault(dir.path()));
        let replica = Arc::new(Replica::new(Arc::clone(&database)));
        Self {
            _dir: dir,
            replica,
            database,
        }
    }

    /// A device that holds at most `bytes` per scope and `bytes` of the changes that have none.
    pub fn with_hold_limit(bytes: usize) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let limits = haex_crdt::HoldLimits {
            per_scope_bytes: bytes,
            unscoped_bytes: bytes,
        };
        let database = Arc::new(open_vault_limited(
            dir.path(),
            haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
            limits,
        ));
        let replica = Arc::new(Replica::new(Arc::clone(&database)));
        Self {
            _dir: dir,
            replica,
            database,
        }
    }

    /// A device whose vault signs and verifies with the app's provider, [`DeviceSigner`]: it
    /// trusts the devices its stored device lists name, and before any list only itself.
    pub fn with_device_signer() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = vault_config_with(
            "sync-test-passphrase",
            &dir.path().join("vault.db"),
            HaexBootstrap::new(installation_id_path(dir.path())),
            true,
        );
        let database = Arc::new(Database::open(config).expect("open vault"));
        let replica = Arc::new(Replica::new(Arc::clone(&database)));
        Self {
            _dir: dir,
            replica,
            database,
        }
    }

    /// A device whose replica counts its work with `gate`, as the sync service's does.
    pub fn with_gate(gate: crate::vault_gate::VaultGate) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = Arc::new(open_vault(dir.path()));
        let replica = Arc::new(Replica::tracked(Arc::clone(&database), gate));
        Self {
            _dir: dir,
            replica,
            database,
        }
    }

    pub fn db(&self) -> &Database {
        self.replica.db()
    }

    /// A request handle on this device's vault, as the app's commands get one.
    pub fn vault_db(&self) -> crate::vault_gate::VaultDb {
        crate::vault_gate::VaultGate::new()
            .vault_db(Arc::clone(&self.database))
            .expect("a vault handle")
    }

    /// A request handle on this device's vault, counted by `gate` like the app's are.
    pub fn vault_db_on(&self, gate: &crate::vault_gate::VaultGate) -> crate::vault_gate::VaultDb {
        gate.vault_db(Arc::clone(&self.database))
            .expect("a vault handle")
    }

    /// The open vault database.
    pub fn database(&self) -> Arc<Database> {
        Arc::clone(&self.database)
    }

    /// The directory holding this device's vault file.
    /// The installation of this device: the one its bootstrap made the device key for.
    pub fn installation(&self) -> uuid::Uuid {
        crate::identity::read_or_mint_installation_uuid(&installation_id_path(self.dir()))
            .expect("installation id")
    }

    pub fn dir(&self) -> &Path {
        self._dir.path()
    }

    /// Pulls everything `from` has and this device lacks, as one pull.
    pub fn pull_from(&self, from: &Device) -> Vec<Received> {
        self.try_pull_from(from, PAGE_BUDGET).expect("pull")
    }

    /// [`Device::pull_from`] with pages of `budget` bytes.
    pub fn try_pull_from(
        &self,
        from: &Device,
        budget: usize,
    ) -> Result<Vec<Received>, InboundError> {
        pull_into(&self.replica, from, budget)
    }
}

/// Pulls everything `from` has and `replica` lacks, as one pull with pages of `budget` bytes.
pub fn pull_into(
    replica: &Replica,
    from: &Device,
    budget: usize,
) -> Result<Vec<Received>, InboundError> {
    let theirs = replica.pull_vector()?;
    let mut outbox = serve_pull_with_budget(&from.replica, &theirs, budget)?;
    let mut inbox = Inbox::new();
    let mut received = Vec::new();
    while let Some(page) = outbox.next_page() {
        received.push(inbox.receive(replica, page)?);
    }
    Ok(received)
}

/// A device of a vault together with its keys.
pub struct Member {
    pub device: Device,
    pub keys: crate::sync::keys::DeviceKeys,
    pub vault: [u8; 32],
    /// The installation the device keys were made for.
    pub installation: uuid::Uuid,
}

impl Member {
    /// How the member presents itself in a handshake.
    pub fn local(&self) -> crate::sync::handshake::Local<'_> {
        crate::sync::handshake::Local {
            keys: &self.keys,
            vault: self.vault,
            schema: crate::sync::handshake::local_schema(),
        }
    }

    /// The first device of a fresh vault: main device on list generation 1.
    pub fn genesis() -> Self {
        Self::genesis_on(Device::new())
    }

    /// [`Member::genesis`] on `device`.
    pub fn genesis_on(device: Device) -> Self {
        let installation = device.installation();
        let state = crate::sync::genesis::ensure_sync_state(device.db(), installation, true)
            .expect("genesis");
        let keys = crate::storage::query::read(device.db(), |r| {
            crate::sync::keys::load_device_keys(r, installation)
        })
        .expect("read keys")
        .expect("keys");
        Self {
            device,
            keys,
            vault: state.vault_pubkey.expect("identity"),
            installation,
        }
    }

    /// A second installation of `main`'s vault: it holds `main`'s data and
    /// its own keys, but no list names it yet.
    pub fn join(main: &Member) -> Self {
        let device = Device::new();
        device.pull_from(&main.device);
        let installation = device.installation();
        let keys = device
            .db()
            .write(|tx| crate::sync::keys::ensure_device_keys(tx, installation, 1))
            .expect("keys");
        Self {
            device,
            keys,
            vault: main.vault,
            installation,
        }
    }

    /// A copy of this member's vault file opened by a new installation, as
    /// when the file is copied to another computer: the file is taken as it is
    /// (the source keeps running), the copy gets its own installation id, and
    /// genesis runs on it without permission to mint a vault. Returns the
    /// copy and what genesis found.
    pub fn copy_of(&self) -> (Member, crate::sync::genesis::SyncState) {
        let (device, installation) = self.opened_copy();
        let state = crate::sync::genesis::ensure_sync_state(device.db(), installation, false)
            .expect("genesis on the copy");
        (self.member_of_copy(device, installation), state)
    }

    /// A copy opened as in [`Member::copy_of`], but where the process ended after the bootstrap
    /// created the installation's keys and before genesis ran: the keys are in the file, the open
    /// no longer knows that it created them, and no genesis has run on the copy.
    pub fn copy_after_a_restart(&self) -> (Member, uuid::Uuid) {
        let (device, installation) = self.opened_copy();
        if let Ok(Some(signer)) = DeviceSigner::of(device.db()) {
            signer.take_created_key(installation);
        }
        (self.member_of_copy(device, installation), installation)
    }

    fn opened_copy(&self) -> (Device, uuid::Uuid) {
        #[allow(clippy::disallowed_methods)]
        self.device
            .db()
            .with_connection(|conn| {
                Ok(conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?)
            })
            .expect("checkpoint the source");
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::copy(
            self.device.dir().join("vault.db"),
            dir.path().join("vault.db"),
        )
        .expect("copy the vault file");
        let database = Arc::new(open_vault(dir.path()));
        let replica = Arc::new(Replica::new(Arc::clone(&database)));
        let device = Device {
            _dir: dir,
            replica,
            database,
        };
        let installation =
            crate::identity::read_or_mint_installation_uuid(&installation_id_path(device.dir()))
                .expect("installation id");
        (device, installation)
    }

    fn member_of_copy(&self, device: Device, installation: uuid::Uuid) -> Member {
        let keys = crate::storage::query::read(device.db(), |r| {
            crate::sync::keys::load_device_keys(r, installation)
        })
        .expect("read keys")
        .expect("the copy has keys of its own");
        Member {
            device,
            keys,
            vault: self.vault,
            installation,
        }
    }

    /// Issues the next list generation on this main device, built by `edit`
    /// from the effective one.
    pub fn issue_list(
        &self,
        edit: impl FnOnce(crate::sync::device_list::DeviceList) -> crate::sync::device_list::DeviceList,
    ) {
        use crate::sync::{device_list, keys};
        self.device
            .db()
            .write(|tx| {
                let secret = keys::vault_secret(tx)?.expect("a main device");
                let valid = device_list::valid_lists(&device_list::load_all(tx)?, &self.vault);
                let effective = device_list::effective(&valid).expect("a list").clone();
                let next = device_list::DeviceList {
                    generation: effective.list.generation + 1,
                    base_list_hash: Some(effective.hash),
                    issued_by: self.keys.device_pubkey,
                    ..effective.list
                };
                let signed = device_list::sign_list(edit(next), &secret)
                    .map_err(haex_crdt::Error::consumer)?;
                device_list::insert(tx, &signed)
            })
            .expect("issue list");
    }

    /// Lists `other` as a linked device in a new generation.
    pub fn add(&self, other: &Member) {
        let entry = crate::sync::device_list::ListedDevice {
            device_pubkey: other.keys.device_pubkey,
            endpoint_id: other.keys.endpoint_id,
            role: crate::sync::device_list::Role::Linked,
            vault_device_uuid: other.device.db().device_id(),
            name_sealed: Vec::new(),
            added_at: 2,
        };
        self.issue_list(|mut list| {
            list.devices.push(entry);
            list
        });
    }
}
