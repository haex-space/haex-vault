//! Downloading, checking, decrypting and keeping the files of received messages, and the loop that does it while the vault is open.

use super::super::blossom::{self, Server};
use super::super::crypto::{self, Decryptor};
use super::{blossom_error, invalid, set_state, ChatFiles, Receive, LOOK_AGAIN, PROGRESS_EVERY};
use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::{envelope, receive, settings};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;
use crate::sync::keys::hex;
use haex_crdt::rusqlite::params;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

impl ChatFiles {
    /// Downloads, checks, decrypts and keeps the file of attachment `id` (FR-032). The bytes go into
    /// the store as they come; the file shows only after both hashes were checked.
    pub async fn download(&self, id: &str) -> Result<()> {
        let attachment_id = id.to_owned();
        let row = self
            .db
            .read(move |r| {
                r.query_row(
                    "SELECT blossom_url, blob_sha256, blob_key, sha256, COALESCE(size, 0), \
                       message_id, inline \
                     FROM chat_attachments WHERE id = ?1 AND kind = 'file'",
                    params![attachment_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<Vec<u8>>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, i64>(4)?,
                            row.get::<_, String>(5)?,
                            row.get::<_, i64>(6)? != 0,
                        ))
                    },
                )
            })
            .await?;
        let Some((Some(url), Some(blob), Some(key), Some(sha256), size, message_id, inline)) = row
        else {
            return Err(HaexError::NotFound {
                name: "chat attachment".into(),
            });
        };
        let key: [u8; 32] = key.try_into().map_err(|_| invalid("chat.file.damaged"))?;
        let size = u64::try_from(size).unwrap_or(0);
        if size > crypto::MAX_PLAINTEXT {
            self.record(id, "failed", 0, size, Some("chat.file.tooLarge"))
                .await?;
            return Err(invalid("chat.file.tooLarge"));
        }
        self.record(id, "downloading", 0, size, None).await?;
        let own = self.server().await.ok().flatten();
        // A message file this device holds already is read from that copy: unpacking it may have
        // been cut off, and the server may have dropped the blob since.
        let received = if inline && self.holds(id, &sha256).await {
            Ok(())
        } else {
            self.receive(id, &url, &blob, &key, &sha256, size, own.as_ref())
                .await
        };
        // The attachments a message file carries become rows before it shows as stored, so a window
        // that reloads then finds them.
        let received = match received {
            Ok(()) if inline => self.unpack(id, &message_id, &sha256).await,
            other => other,
        };
        match received {
            Ok(()) => self.record(id, "stored", size, size, None).await,
            Err(Receive::Gone) => self.record(id, "gone", 0, size, None).await,
            Err(Receive::Blossom(error)) => {
                let code = error.code();
                self.record(id, "failed", 0, size, Some(&code)).await?;
                Err(blossom_error(error))
            }
            Err(Receive::Damaged(error)) => {
                self.record(id, "failed", 0, size, Some("chat.file.damaged"))
                    .await?;
                Err(error)
            }
            Err(Receive::Store(error)) => {
                self.record(id, "failed", 0, size, Some("chat.file.storeFailed"))
                    .await?;
                Err(error)
            }
        }
    }

    /// Whether the own copy of attachment `id` is the file with `sha256`.
    async fn holds(&self, id: &str, sha256: &str) -> bool {
        matches!(self.store.get(id).await, Ok(Some(bytes)) if hex(&Sha256::digest(&bytes)) == sha256)
    }

    /// Writes the rows of the attachments the stored message file `id` of `message_id` carries
    /// (research R2 as amended 2026-12-23) and wakes the downloads for them. A file that is no
    /// message file is damaged, and its copy goes.
    async fn unpack(
        &self,
        id: &str,
        message_id: &str,
        sha256: &str,
    ) -> std::result::Result<(), Receive> {
        let carried = match self.store.get(id).await.map_err(Receive::Store)? {
            Some(bytes) => envelope::read_message_file(&bytes).map_err(Receive::Damaged),
            None => Err(Receive::Damaged(invalid("chat.file.damaged"))),
        };
        let carried = match carried {
            Ok(body) => body.attachments,
            Err(error) => {
                if let Err(removed) = self.store.remove(id).await {
                    log::warn!("chat: a damaged message file was not deleted: {removed}");
                }
                return Err(error);
            }
        };
        if carried.is_empty() {
            return Ok(());
        }
        let message_id = Uuid::parse_str(message_id)
            .map_err(|_| Receive::Damaged(invalid("chat.file.damaged")))?;
        let (attachment_id, sha256) = (id.to_owned(), sha256.to_owned());
        self.db
            .write(move |tx| {
                // The row that named this file, with its message: either may be gone by now.
                let present: Option<i64> = tx.query_row(
                    "SELECT 1 FROM chat_attachments a \
                     JOIN chat_peer_messages m ON m.id = a.message_id \
                     WHERE a.id = ?1 AND a.sha256 = ?2",
                    params![attachment_id, sha256],
                    |row| row.get(0),
                )?;
                if present.is_some() {
                    receive::insert_carried(tx, message_id, &carried)?;
                }
                Ok(())
            })
            .await
            .map_err(Receive::Store)?;
        self.wake.notify_one();
        Ok(())
    }

    /// The streaming part of [`Self::download`]: bytes in, plaintext out into the store.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn receive(
        &self,
        id: &str,
        url: &str,
        blob: &str,
        key: &[u8; 32],
        plaintext_sha256: &str,
        size: u64,
        own: Option<&Server>,
    ) -> std::result::Result<(), Receive> {
        let same_attachment = self.store.lock_attachment(id).await;
        let mut stream = blossom::download(
            url,
            blob,
            crypto::ciphertext_len(size),
            own,
            self.resolver.as_ref(),
        )
        .await
        .map_err(Receive::from)?;
        let mut writer = self
            .store
            .writer_with_lock(id, same_attachment)
            .await
            .map_err(Receive::Store)?;
        let mut decryptor = Decryptor::new(key, plaintext_sha256);
        let mut last = tokio::time::Instant::now();
        let outcome: std::result::Result<(), Receive> = async {
            loop {
                let Some(piece) = stream.chunk().await.map_err(Receive::from)? else {
                    break;
                };
                let plain = decryptor.push(&piece).map_err(Receive::Damaged)?;
                if !plain.is_empty() {
                    writer.push(&plain).await.map_err(Receive::Store)?;
                }
                if last.elapsed() >= PROGRESS_EVERY {
                    last = tokio::time::Instant::now();
                    self.report(id, "downloading", stream.received(), size, None);
                }
            }
            // The ciphertext is the blob that was named; now the plaintext is checked.
            let rest = decryptor.finish().map_err(Receive::Damaged)?;
            writer.push(&rest).await.map_err(Receive::Store)
        }
        .await;
        match outcome {
            Ok(()) => writer.commit().await.map_err(Receive::Store),
            Err(error) => {
                writer.abort().await;
                Err(error)
            }
        }
    }

    pub(super) async fn record(
        &self,
        id: &str,
        state: &'static str,
        done: u64,
        size: u64,
        error: Option<&str>,
    ) -> Result<()> {
        let (attachment_id, kept) = (id.to_owned(), error.map(str::to_owned));
        let now = now_ms();
        self.db
            .write(move |tx| {
                set_state(tx, &attachment_id, state, done, kept.as_deref(), now)?;
                Ok(())
            })
            .await?;
        // After the row, so a window that reloads on the event reads the new state.
        self.report(id, state, done, size, error);
        Ok(())
    }

    /// Downloads every file this device has not looked at yet, up to its limit; marks larger ones
    /// `pending`. `restart` (at the vault's opening) also takes the ones cut off or failed before.
    pub async fn download_due(&self, restart: bool) -> Result<()> {
        // A failed look for blobs to delete must not keep the downloads from running.
        if let Err(error) = self.retry_orphan_deletes().await {
            log::warn!("chat: failed blob deletions were not retried: {error}");
        }
        let device = self.device;
        let (limit, due) = self
            .db
            .read(move |r| {
                let limit = settings::auto_limit(r, device)?;
                let states = if restart {
                    "f.state IS NULL OR f.state IN ('downloading', 'failed')"
                } else {
                    "f.state IS NULL"
                };
                let due = r.query_map(
                    &format!(
                        "SELECT a.id, COALESCE(a.size, 0), a.inline FROM chat_attachments a \
                         LEFT JOIN chat_attachment_files_no_sync f ON f.attachment_id = a.id \
                         WHERE a.kind = 'file' AND ({states}) AND EXISTS \
                           (SELECT 1 FROM chat_peer_messages m WHERE m.id = a.message_id)"
                    ),
                    params![],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)? != 0,
                        ))
                    },
                )?;
                Ok((limit, due))
            })
            .await?;
        for (id, size, inline) in due {
            let size = u64::try_from(size).unwrap_or(0);
            let bounded_message = inline && size <= envelope::MAX_MESSAGE_FILE_BYTES;
            if size > limit && !(limit > 0 && bounded_message) {
                self.record(&id, "pending", 0, size, None).await?;
                continue;
            }
            if let Err(error) = self.download(&id).await {
                log::info!("chat: a file was not downloaded: {error}");
            }
        }
        Ok(())
    }

    /// Downloads until the vault closes: what is due at the start, after each wake and every
    /// [`LOOK_AGAIN`].
    pub async fn run(self: Arc<Self>, closing: CancellationToken) {
        let mut tick =
            tokio::time::interval_at(tokio::time::Instant::now() + LOOK_AGAIN, LOOK_AGAIN);
        let mut restart = true;
        loop {
            if let Err(error) = self.download_due(restart).await {
                log::warn!("chat: due downloads not looked at: {error}");
            }
            restart = false;
            tokio::select! {
                () = closing.cancelled() => return,
                () = self.wake.notified() => {}
                _ = tick.tick() => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
