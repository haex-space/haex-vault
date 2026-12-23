//! Sending a message with files or a long text: the server check, the wrap and the removal of copies after a failure.

use super::super::blossom::Server;
use super::super::crypto::FileKey;
use super::{
    blossom_error, invalid, remaining_message_limit, secret_of, server_address, set_state,
    ChatFiles, Picked, Prepared, Progress, Uploaded,
};
use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::envelope::{self, Attachment, MESSAGE_FILE_NAME, MESSAGE_MIME};
use crate::chat::peer::session::Me;
use crate::chat::peer::{ids, receive, send, settings};
use crate::error::Result;
use haex_crdt::rusqlite::params;
use uuid::Uuid;

impl ChatFiles {
    pub(super) fn report(
        &self,
        attachment_id: &str,
        state: &str,
        bytes_done: u64,
        size: u64,
        error: Option<&str>,
    ) {
        if let Some(progress) = &self.progress {
            progress(Progress {
                attachment_id: attachment_id.to_owned(),
                direction: "down",
                state: state.to_owned(),
                bytes_done,
                bytes_total: size,
                error: error.map(str::to_owned),
            });
        }
    }

    /// The vault's Blossom-Server, checked; `chat.file.noServer` when the user chose none (FR-038).
    pub(super) async fn server(&self) -> Result<Option<Server>> {
        let Some(address) = self.db.read(|r| Ok(settings::blossom_server(r)?)).await? else {
            return Ok(None);
        };
        Server::new(&address, self.resolver.as_ref())
            .await
            .map(Some)
            .map_err(blossom_error)
    }

    /// Sends `text` and `files` to the direct conversation or the notes `thread_id`: uploads every file first,
    /// keeps the own copies, then queues the message (FR-031). A message that does not fit one wrap
    /// goes whole as a message file with a preview (research R2 as amended 2026-12-23). A retry
    /// with the same `event_id` answers the first message and uploads nothing.
    pub async fn send(
        &self,
        me: &Me,
        thread_id: Uuid,
        event_id: &str,
        text: &str,
        files: Vec<Picked>,
    ) -> Result<Uuid> {
        let (check_me, check_event) = (me.clone(), event_id.to_owned());
        let (sent, peer) = self
            .db
            .read(move |r| {
                Ok((
                    send::sent_already(r, &check_me, thread_id, &check_event)?,
                    send::recipient(r, &check_me, thread_id)?,
                ))
            })
            .await?;
        if let Some(message_id) = sent {
            return Ok(message_id);
        }
        envelope::checked_body(text, files.len())?;
        let server = self
            .server()
            .await?
            .ok_or_else(|| invalid("chat.file.noServer"))?;
        let message_id = ids::message_id(thread_id, &me.vault_hex, event_id);
        // Every file is read once first: the server is asked, and the upload signed, with hashes of
        // the whole file, and the files of one message may together be no more than the limit.
        let mut prepared = Vec::with_capacity(files.len());
        let mut total = 0_u64;
        for file in files {
            let file = self.prepare(file).await?;
            total += file.facts.plaintext_len;
            remaining_message_limit(total)?;
            prepared.push(file);
        }
        // Keep upload, local copies, queueing, and failure cleanup for one message together. A
        // second call may have passed the first idempotency check while this one was measuring.
        let message_lock = format!("message:{message_id}");
        let _same_message = self.store.lock_attachment(&message_lock).await;
        let (check_me, check_event) = (me.clone(), event_id.to_owned());
        if let Some(message_id) = self
            .db
            .read(move |r| Ok(send::sent_already(r, &check_me, thread_id, &check_event)?))
            .await?
        {
            return Ok(message_id);
        }
        let mut uploaded = Vec::with_capacity(prepared.len() + 1);
        for file in prepared {
            match self.upload(&server, file).await {
                Ok(file) => uploaded.push(file),
                Err(error) => {
                    self.delete_unqueued(&server, &credentials(&uploaded)).await;
                    return Err(error);
                }
            }
        }
        let attachments: Vec<Attachment> = uploaded
            .iter()
            .map(|file| Attachment::File(file.attachment.clone()))
            .collect();
        // The message file is the first attachment, and what it carries follows it (the receiver
        // writes the same rows when it has read the file).
        let (sent_attachments, carried) = match self
            .message_file(&server, me, thread_id, text, &attachments, total)
            .await
        {
            Ok(None) => (attachments, None),
            Ok(Some(file)) => {
                let sent = vec![Attachment::File(file.attachment.clone())];
                uploaded.insert(0, file);
                (sent, Some(attachments))
            }
            Err(error) => {
                self.delete_unqueued(&server, &credentials(&uploaded)).await;
                return Err(error);
            }
        };
        let cleanup_credentials = credentials(&uploaded);
        for (index, file) in uploaded.iter().enumerate() {
            let id = ids::attachment_id(message_id, index).to_string();
            if let Err(error) = self
                .keep(
                    &id,
                    &file.source,
                    file.attachment.size,
                    &file.attachment.sha256,
                )
                .await
            {
                self.delete_unqueued(&server, &cleanup_credentials).await;
                self.discard_copies(message_id, index + 1).await;
                return Err(error);
            }
        }
        let copies = uploaded.len();
        let pending = match self.expected_devices(me, &peer).await {
            Ok(pending) => pending,
            Err(error) => {
                self.delete_unqueued(&server, &cleanup_credentials).await;
                self.discard_copies(message_id, copies).await;
                return Err(error);
            }
        };
        let text = if carried.is_some() {
            envelope::preview(text)
        } else {
            text.to_owned()
        };
        let (me, event_id) = (me.clone(), event_id.to_owned());
        let base = server_address(&server);
        let now = now_ms();
        let queued = self
            .db
            .write(move |tx| {
                let id = send::message(
                    tx,
                    &me,
                    thread_id,
                    &event_id,
                    &text,
                    sent_attachments,
                    now,
                )?;
                if let Some(carried) = &carried {
                    receive::insert_carried(tx, id, carried)?;
                }
                for (index, file) in uploaded.iter().enumerate() {
                    let attachment_id = ids::attachment_id(id, index).to_string();
                    tx.execute(
                        "INSERT OR REPLACE INTO chat_blobs_no_sync (blob_sha256, server, signer, \
                           upload_secret, key_entry_id, attachment_id, pending_devices, uploaded_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            file.attachment.blossom.sha256,
                            base,
                            file.signer.public_key().to_hex(),
                            secret_of(&file.signer, file.key_entry.as_deref()),
                            file.key_entry,
                            attachment_id,
                            pending,
                            now
                        ],
                    )?;
                    set_state(
                        tx,
                        &attachment_id,
                        "stored",
                        file.attachment.size,
                        None,
                        now,
                    )?;
                }
                Ok(id)
            })
            .await;
        match queued {
            Ok(id) => Ok(id),
            Err(error) => {
                self.delete_unqueued(&server, &cleanup_credentials).await;
                self.discard_copies(message_id, copies).await;
                Err(error)
            }
        }
    }

    /// The message file of `text` with the uploaded `attachments`, uploaded, when their message
    /// does not fit one wrap (research R2 as amended 2026-12-23); `None` when it fits. `total` is
    /// what the attachments take of the limit of one message.
    async fn message_file(
        &self,
        server: &Server,
        me: &Me,
        thread_id: Uuid,
        text: &str,
        attachments: &[Attachment],
        total: u64,
    ) -> Result<Option<Uploaded>> {
        let (probe_me, probe_text, probe) = (me.clone(), text.to_owned(), attachments.to_vec());
        let now = now_ms();
        let fits = self
            .db
            .read(move |r| {
                Ok(send::fits(
                    r,
                    &probe_me,
                    thread_id,
                    &probe_text,
                    &probe,
                    now,
                )?)
            })
            .await?;
        if fits {
            return Ok(None);
        }
        let bytes = envelope::message_file(text, attachments)?;
        let file = Picked::in_memory(MESSAGE_FILE_NAME, MESSAGE_MIME, bytes, true);
        let prepared = self.prepare(file).await?;
        remaining_message_limit(total + prepared.facts.plaintext_len)?;
        self.upload(server, prepared).await.map(Some)
    }

    /// `file` with a fresh key, read once for its length and hashes.
    async fn prepare(&self, file: Picked) -> Result<Prepared> {
        let key = FileKey::generate()?;
        let facts = self.measure(&file, &key).await?;
        Ok(Prepared { file, key, facts })
    }

    /// Deletes the own copies of the first `count` files of a message that was not queued, so a
    /// failed send leaves no file nothing refers to.
    pub(super) async fn discard_copies(&self, message_id: Uuid, count: usize) {
        for index in 0..count {
            let id = ids::attachment_id(message_id, index).to_string();
            if let Err(error) = self.store.remove(&id).await {
                log::warn!("chat: an unsent file's own copy was not deleted: {error}");
            }
        }
    }
}

/// What deletes the uploaded blobs of a message that was not queued.
fn credentials(uploaded: &[Uploaded]) -> Vec<(nostr::key::Keys, String, Option<String>)> {
    uploaded
        .iter()
        .map(|file| {
            (
                file.signer.clone(),
                file.attachment.blossom.sha256.clone(),
                file.key_entry.clone(),
            )
        })
        .collect()
}
