//! The Abacus credential across devices (spec 096, T026): two real replicas exchange their changes
//! through the pull of spec 024, each with the vault of its own. A credential saved on one device
//! is read on the other without a connect step; concurrent saves in one scope settle on the newest
//! entry; a disconnect arrives; and one device's entry survives the other's save. No real account
//! is used.

// These tests read raw vault state that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

#[path = "common/test_signers.rs"]
mod test_signers;

use std::sync::Arc;

use haex_crdt::Database;

use haex_lib::providers::delegate_credential::{self, Read, KIND_DEVICE_CODE};
use haex_lib::sync::inbound::Inbox;
use haex_lib::sync::outbound::serve_pull_with_budget;
use haex_lib::sync::replica::Replica;
use haex_lib::vault_gate::{VaultDb, VaultGate};

const BUDGET: usize = 8 * 1024 * 1024;
const VENDOR: &str = "abacusai";

const ACCOUNT: uuid::Uuid = uuid::Uuid::from_u128(1);
const FIRST_ACCOUNT: uuid::Uuid = ACCOUNT;
const SECOND_ACCOUNT: uuid::Uuid = uuid::Uuid::from_u128(2);

struct Dev {
    _dir: tempfile::TempDir,
    replica: Replica,
    db: VaultDb,
}

impl Dev {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let config =
            test_signers::trusting_vault_config(&uuid::Uuid::new_v4().to_string(), dir.path());
        let database = Arc::new(Database::open(config).expect("open vault"));
        let db = VaultGate::new()
            .vault_db(Arc::clone(&database))
            .expect("open the gate");
        Self {
            _dir: dir,
            replica: Replica::new(database),
            db,
        }
    }

    async fn secret(&self, account: uuid::Uuid) -> Option<String> {
        match delegate_credential::read(&self.db, VENDOR, account)
            .await
            .expect("read")
        {
            Read::Ready(credential) => Some(credential.secret().to_owned()),
            Read::Missing => None,
        }
    }

    async fn save(&self, secret: &str, account: uuid::Uuid) {
        delegate_credential::save(&self.db, VENDOR, KIND_DEVICE_CODE, secret, account, false)
            .await
            .expect("save");
    }
}

/// What `to` pulls from `from`, whole.
fn pull(from: &Dev, to: &Dev) {
    let theirs = to.replica.progress().expect("progress");
    let mut outbox = serve_pull_with_budget(&from.replica, &theirs, BUDGET).expect("serve");
    let mut inbox = Inbox::new();
    while let Some(page) = outbox.next_page() {
        inbox.receive(&to.replica, page).expect("receive a page");
    }
}

/// Both directions, twice, so everything has settled.
fn settle(a: &Dev, b: &Dev) {
    for _ in 0..2 {
        pull(a, b);
        pull(b, a);
    }
}

#[tokio::test]
async fn a_credential_saved_on_one_device_is_read_on_the_other_without_connecting() {
    let (a, b) = (Dev::new(), Dev::new());
    assert_eq!(b.secret(ACCOUNT).await, None, "nothing before the sync");

    a.save("code-from-a", ACCOUNT).await;
    settle(&a, &b);

    assert_eq!(b.secret(ACCOUNT).await.as_deref(), Some("code-from-a"));
}

#[tokio::test]
async fn a_disconnect_on_one_device_arrives_on_the_other() {
    let (a, b) = (Dev::new(), Dev::new());
    a.save("code-from-a", ACCOUNT).await;
    settle(&a, &b);
    assert!(b.secret(ACCOUNT).await.is_some());

    delegate_credential::delete(&a.db, VENDOR)
        .await
        .expect("delete");
    settle(&a, &b);

    assert_eq!(b.secret(ACCOUNT).await, None);
}

#[tokio::test]
async fn saves_of_one_account_on_two_devices_settle_on_one_entry_after_the_next_save() {
    let (a, b) = (Dev::new(), Dev::new());
    a.save("code-from-a", ACCOUNT).await;
    // The entries must differ in `updated_at`, which has a resolution of a second.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    b.save("code-from-b", ACCOUNT).await;
    settle(&a, &b);

    // Both entries exist on both devices; the newest is the one that is read.
    assert_eq!(a.secret(ACCOUNT).await.as_deref(), Some("code-from-b"));
    assert_eq!(b.secret(ACCOUNT).await.as_deref(), Some("code-from-b"));

    // A save on one device removes the older entry there, and that removal travels.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    a.save("code-after", ACCOUNT).await;
    settle(&a, &b);
    assert_eq!(a.secret(ACCOUNT).await.as_deref(), Some("code-after"));
    assert_eq!(b.secret(ACCOUNT).await.as_deref(), Some("code-after"));
}

#[tokio::test]
async fn one_accounts_entry_survives_another_accounts_save() {
    let (a, b) = (Dev::new(), Dev::new());
    a.save("code-of-a", FIRST_ACCOUNT).await;
    b.save("code-of-b", SECOND_ACCOUNT).await;
    settle(&a, &b);

    for dev in [&a, &b] {
        assert_eq!(
            dev.secret(FIRST_ACCOUNT).await.as_deref(),
            Some("code-of-a")
        );
        assert_eq!(
            dev.secret(SECOND_ACCOUNT).await.as_deref(),
            Some("code-of-b")
        );
    }

    // The second account signs in again: the first one's entry is still there on both.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    b.save("new-code-of-b", SECOND_ACCOUNT).await;
    settle(&a, &b);
    for dev in [&a, &b] {
        assert_eq!(
            dev.secret(FIRST_ACCOUNT).await.as_deref(),
            Some("code-of-a")
        );
        assert_eq!(
            dev.secret(SECOND_ACCOUNT).await.as_deref(),
            Some("new-code-of-b")
        );
    }
}
