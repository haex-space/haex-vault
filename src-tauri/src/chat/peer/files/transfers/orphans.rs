//! Deleting blobs of a send that failed before its message was queued, and retrying the deletions recorded for later.

use super::super::blossom::Server;
use super::{secret_of, ChatFiles, ORPHAN_ATTACHMENT_PREFIX};
use crate::chat::peer::delivery::now_ms;
use crate::error::Result;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use nostr::key::Keys;

impl ChatFiles {
    /// Deletes blobs after a send failed before its message was queued. If a server is offline,
    /// keep the deletion credentials locally and retry when due downloads are checked.
    pub(super) async fn delete_unqueued(
        &self,
        server: &Server,
        uploaded: &[(Keys, String, Option<String>)],
    ) {
        for (signer, blob, key_entry) in uploaded {
            if server
                .delete(signer, blob, self.resolver.as_ref())
                .await
                .is_ok()
            {
                continue;
            }
            let (blob, address, secret, key_entry, signer, attachment_id) = (
                blob.clone(),
                server.address().to_owned(),
                secret_of(signer, key_entry.as_deref()),
                key_entry.clone(),
                signer.public_key().to_hex(),
                format!("{ORPHAN_ATTACHMENT_PREFIX}{blob}"),
            );
            let now = now_ms();
            if let Err(error) = self
                .db
                .write(move |tx| {
                    tx.execute(
                        "INSERT OR REPLACE INTO chat_blobs_no_sync (blob_sha256, server, signer, \
                           upload_secret, key_entry_id, attachment_id, pending_devices, uploaded_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, '[]', ?7)",
                        params![blob, address, signer, secret, key_entry, attachment_id, now],
                    )?;
                    Ok(())
                })
                .await
            {
                log::warn!("chat: could not retain a failed blob deletion for retry: {error}");
            }
        }
    }

    /// Retries deletions recorded when a send failed before queueing its message.
    pub(super) async fn retry_orphan_deletes(&self) -> Result<()> {
        let rows = self
            .db
            .read(|r| {
                let prefix = format!("{ORPHAN_ATTACHMENT_PREFIX}%");
                r.query_map(
                    "SELECT blob_sha256, server, signer, upload_secret, key_entry_id \
                     FROM chat_blobs_no_sync WHERE attachment_id LIKE ?1",
                    &[&prefix],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, Option<Vec<u8>>>(3)?,
                            row.get::<_, Option<String>>(4)?,
                        ))
                    },
                )
            })
            .await?;
        for (blob, address, signer, secret, key_entry) in rows {
            let keys = match (secret, key_entry) {
                (Some(secret), _) => match nostr::key::SecretKey::from_slice(&secret) {
                    Ok(secret) => Keys::new(secret),
                    Err(_) => continue,
                },
                // Signed with the upload key: its secret is in the password manager only.
                (None, Some(entry)) => match self.key_of_entry(&entry).await {
                    Some(keys) => keys,
                    None => {
                        log::debug!(
                            "chat: a queued Blossom deletion is waiting for its upload key"
                        );
                        continue;
                    }
                },
                (None, None) => continue,
            };
            if keys.public_key().to_hex() != signer {
                log::debug!("chat: the available key does not match the queued Blossom deletion");
                continue;
            }
            let Ok(server) = Server::new(&address, self.resolver.as_ref()).await else {
                continue;
            };
            if server
                .delete(&keys, &blob, self.resolver.as_ref())
                .await
                .is_ok()
            {
                self.db
                    .write(move |tx| {
                        tx.execute(
                            "DELETE FROM chat_blobs_no_sync WHERE blob_sha256 = ?1 AND attachment_id LIKE ?2",
                            params![blob, format!("{ORPHAN_ATTACHMENT_PREFIX}%")],
                        )?;
                        Ok(())
                    })
                    .await?;
            }
        }
        Ok(())
    }
}
