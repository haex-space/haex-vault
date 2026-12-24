//! Reading a received file for the window: its text, name and media type, the viewer's file and a copy for the system app.

use super::ChatFiles;
use crate::chat::peer::envelope;
use crate::error::{HaexError, Result};
use crate::files::encrypted::opened;
use crate::files::encrypted::source::EncryptedFile;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use std::path::PathBuf;

impl ChatFiles {
    /// The full text of the message whose message file is attachment `id`, from this device's copy
    /// (research R2 as amended 2026-12-23); not a reader of other files. `NotFound` while this
    /// device holds no copy yet.
    pub async fn text(&self, id: &str) -> Result<String> {
        let attachment_id = id.to_owned();
        let inline = self
            .db
            .read(move |r| {
                r.query_row(
                    "SELECT inline FROM chat_attachments WHERE id = ?1 AND kind = 'file'",
                    params![attachment_id],
                    |row| row.get::<_, i64>(0),
                )
            })
            .await?;
        if inline != Some(1) {
            return Err(HaexError::NotFound {
                name: "chat text".into(),
            });
        }
        let bytes = self
            .store
            .get(id)
            .await?
            .ok_or_else(|| HaexError::NotFound {
                name: "chat text file".into(),
            })?;
        Ok(envelope::read_message_file(&bytes)?.text)
    }

    /// The name and media type the sender gave the file of attachment `id`; `NotFound` for an id
    /// that is no file.
    pub(super) async fn name_and_mime(&self, id: &str) -> Result<(Option<String>, Option<String>)> {
        let attachment_id = id.to_owned();
        self.db
            .read(move |r| {
                r.query_row(
                    "SELECT name, mime FROM chat_attachments WHERE id = ?1 AND kind = 'file'",
                    params![attachment_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                        ))
                    },
                )
            })
            .await?
            .ok_or_else(|| HaexError::NotFound {
                name: "chat attachment".into(),
            })
    }

    /// The file of attachment `id` for the viewer: its name, its media type and the file opened for
    /// reading, a window at a time. `NotFound` while this device holds no copy.
    pub async fn view(&self, id: &str) -> Result<(String, String, EncryptedFile)> {
        let (name, mime) = self.name_and_mime(id).await?;
        let file = self
            .store
            .open(id)
            .await?
            .ok_or_else(|| HaexError::NotFound {
                name: "chat file".into(),
            })?;
        Ok((
            name.unwrap_or_default(),
            mime.unwrap_or_else(|| "application/octet-stream".to_owned()),
            file,
        ))
    }

    /// A decrypted copy of the file of attachment `id` for the system's app, named as the sender
    /// named it (see [`ChatFileStore::copy_for_app`](super::super::store::ChatFileStore::copy_for_app)); `None` while the notice has to be shown first.
    pub async fn copy_for_app(
        &self,
        id: &str,
        copies: &opened::OpenedCopies,
        confirmed: bool,
        dont_ask_again: bool,
    ) -> Result<Option<PathBuf>> {
        let (name, _) = self.name_and_mime(id).await?;
        self.store
            .copy_for_app(
                id,
                name.as_deref().unwrap_or_default(),
                copies,
                confirmed,
                dont_ask_again,
            )
            .await
    }
}
