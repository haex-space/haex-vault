//! A stranger's message request in the register of [`crate::consent`] (spec 126 T020).
//!
//! A request is stored and waits until the user answers it, so the register follows what is stored.
//! A no declines it, which blocks the sender until the user takes the block back. A yes reads in the
//! carried card through its preview, which only the window has.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use haex_crdt::rusqlite::params;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::delivery::now_ms;
use super::requests::{self, Answer};
use super::store;
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, Missing, OpenTicket};
use crate::locks::lock_or_recover;
use crate::storage::query::Query as _;
use crate::vault_gate::VaultDb;

/// Tables whose change may open or end a request.
const TABLES: [&str; 3] = [
    "chat_threads",
    "chat_members",
    "haex_contacts_blocked_vaults",
];

/// Changes that follow each other are read once.
const GATHER: Duration = Duration::from_millis(200);

/// The id a request has in the register.
fn id_of(thread: Uuid) -> String {
    format!("message-request:{thread}")
}

pub(crate) struct MessageRequests {
    db: VaultDb,
    /// Sends the answer that a decision queued.
    declined: Arc<dyn Fn() + Send + Sync>,
    /// Each with the name it was asked under.
    open: Mutex<HashMap<Uuid, (String, OpenTicket)>>,
}

impl MessageRequests {
    pub(crate) fn new(db: VaultDb, declined: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        Arc::new(Self {
            db,
            declined,
            open: Mutex::new(HashMap::new()),
        })
    }

    /// Enters what is new and closes what is gone. Blocks on the database.
    pub(crate) fn reconcile(self: &Arc<Self>) {
        // Held over the read, so that an older read does not overwrite a newer one.
        let mut open = lock_or_recover(&self.open);
        let requests = match self.requests() {
            Ok(requests) => requests,
            Err(error) => {
                log::warn!("chat: reading the message requests failed: {error}");
                return;
            }
        };
        open.retain(|thread, (name, _)| requests.iter().any(|(t, n)| t == thread && n == name));
        for (thread, name) in requests {
            open.entry(thread)
                .or_insert_with(|| (name.clone(), self.enter(thread, name)));
        }
    }

    /// The open requests, each with the name its card gives. Reads only those, not the list of
    /// conversations: this runs while others arrive by the thousand.
    fn requests(&self) -> crate::error::Result<Vec<(Uuid, String)>> {
        self.db.read_blocking(|r| -> haex_crdt::Result<_> {
            let ids: Vec<String> = r.query_map(
                "SELECT id FROM chat_threads WHERE state = 'request' AND (peer_vault IS NULL \
                   OR peer_vault NOT IN (SELECT vault_pubkey FROM haex_contacts_blocked_vaults))",
                params![],
                |row| row.get(0),
            )?;
            let mut requests = Vec::new();
            for id in ids {
                let Ok(thread) = Uuid::parse_str(&id) else {
                    continue;
                };
                let name = store::request_card(r, thread)?.map(|signed| signed.card.name);
                requests.push((thread, name.unwrap_or_default()));
            }
            Ok(requests)
        })
    }

    fn enter(self: &Arc<Self>, thread: Uuid, name: String) -> OpenTicket {
        let mut facts = Facts::new(
            ConsentKind::MessageRequest,
            // A stranger's card names them; nothing confirms it.
            Asker::Claimed(name.clone()),
            Lasts::Always,
            Effect::Reversible,
        );
        facts.target = Some(name);
        let requests = Arc::downgrade(self);
        consent::register().enter(
            &id_of(thread),
            facts,
            Some(Missing::Choice),
            Box::new(move |yes| {
                let Some(requests) = requests.upgrade() else {
                    return false;
                };
                if yes {
                    return false;
                }
                // Writing blocks, and whoever decides may be on the async runtime.
                std::thread::spawn(move || requests.decline(thread));
                true
            }),
        )
    }

    fn decline(self: Arc<Self>, thread: Uuid) {
        let now = now_ms();
        let written = self.db.write_blocking(move |tx| {
            requests::answer(tx, thread, Answer::Decline, now).map_err(Into::into)
        });
        match written {
            Ok(()) => (self.declined)(),
            Err(error) => {
                log::warn!("chat: a declined request was not stored: {error}");
                // The request still stands: ask again.
                lock_or_recover(&self.open).remove(&thread);
            }
        }
        self.reconcile();
    }

    /// Reconciles at every change until the session ends, which closes the questions.
    pub(crate) async fn follow(
        self: Arc<Self>,
        mut changes: broadcast::Receiver<Arc<Vec<String>>>,
        token: CancellationToken,
    ) {
        'session: loop {
            let requests = Arc::clone(&self);
            if let Err(error) = tokio::task::spawn_blocking(move || requests.reconcile()).await {
                log::warn!("chat: following the message requests failed: {error}");
            }
            loop {
                let received = tokio::select! {
                    () = token.cancelled() => break 'session,
                    received = changes.recv() => received,
                };
                match received {
                    Ok(tables) if tables.iter().any(|t| TABLES.contains(&t.as_str())) => break,
                    Ok(_) => {}
                    // Fell behind: the requests may have changed.
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => break 'session,
                }
            }
            // A fixed wait, so that a stream of changes does not put the read off for good.
            tokio::select! {
                () = token.cancelled() => break 'session,
                () = tokio::time::sleep(GATHER) => {}
            }
            // What came meanwhile is in the next read.
            changes = changes.resubscribe();
        }
        lock_or_recover(&self.open).clear();
    }
}
