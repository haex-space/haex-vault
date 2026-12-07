//! Preparing and uploading one file with its key, keeping this device's own copy, and who may download it.

use super::super::blossom::{Server, UploadBody};
use super::super::crypto::{self, FileKey, SealedFacts};
use super::super::upload_key::{self, Resolved};
use super::{
    blossom_error, invalid, is_aborted, read_in_pieces, seal_into, ChatFiles, Picked, Prepared,
    Source, Uploaded,
};
use crate::chat::peer::envelope::{BlobRef, FileAttachment};
use crate::chat::peer::session::Me;
use crate::chat::peer::targets;
use crate::error::Result;
use crate::passwords::access::{Grant, GrantAction, Scope};
use crate::passwords::service::PasswordsService;
use crate::sync::keys::hex;
use futures::channel::mpsc;
use futures::StreamExt;
use nostr::key::Keys;
use std::io::{self};

impl ChatFiles {
    /// Reads `file` once, sealing it as it will be sealed for the upload, and answers its length and
    /// hashes. Nothing is kept (research R14 amendment).
    pub(super) async fn measure(&self, file: &Picked, key: &FileKey) -> Result<SealedFacts> {
        let (source, key) = (file.source.clone(), key.clone());
        tokio::task::spawn_blocking(move || crypto::seal_stream(&key, source.open()?, |_| Ok(())))
            .await
            .map_err(|e| invalid(&e.to_string()))?
    }

    /// Encrypts and uploads one file with its key (research R12), asking the server first. The file
    /// is sealed a second time while it is sent, a segment at a time, and must come out as it did
    /// the first time; a file that changed in between is not sent.
    pub(super) async fn upload(&self, server: &Server, prepared: Prepared) -> Result<Uploaded> {
        let Prepared { file, key, facts } = prepared;
        let (signer, key_entry) = self.upload_signer().await?;
        let resolver = self.resolver.as_ref();
        server
            .check_upload(
                &signer,
                &facts.ciphertext_sha256,
                facts.ciphertext_len,
                resolver,
            )
            .await
            .map_err(blossom_error)?;
        let (sender, receiver) = mpsc::channel::<io::Result<Vec<u8>>>(2);
        let body = UploadBody {
            sha256: facts.ciphertext_sha256.clone(),
            size: facts.ciphertext_len,
            chunks: Box::pin(receiver),
        };
        let sealing = {
            let (source, key, expected) = (file.source.clone(), key.clone(), facts.clone());
            tokio::task::spawn_blocking(move || seal_into(&source, &key, &expected, sender))
        };
        let mut progress = |_: u64| {};
        let (sent, sealed) = tokio::join!(
            server.upload(&signer, body, resolver, &mut progress),
            sealing
        );
        let sealed = sealed.map_err(|e| invalid(&e.to_string()))?;
        let descriptor = match (sent, sealed) {
            (Ok(descriptor), Ok(())) => descriptor,
            (Ok(descriptor), Err(error)) => {
                // The server took a blob that is not the file it was told about: take it down.
                let _ = server.delete(&signer, &descriptor.sha256, resolver).await;
                return Err(error);
            }
            // Reading failed or the file changed, and the upload broke because of it.
            (Err(_), Err(error)) if !is_aborted(&error) => return Err(error),
            (Err(error), _) => return Err(blossom_error(error)),
        };
        Ok(Uploaded {
            attachment: FileAttachment {
                name: file.name,
                mime: file.mime,
                size: facts.plaintext_len,
                sha256: facts.plaintext_sha256,
                blossom: BlobRef {
                    url: descriptor.url,
                    sha256: facts.ciphertext_sha256,
                    key: hex(&key.key),
                },
                inline: file.inline,
            },
            signer,
            key_entry,
            source: file.source,
        })
    }

    /// Keeps this device's own copy of a sent file as attachment `id`: the source is read a third
    /// time into the store, and the copy shows only if it is the file that was sent.
    pub(super) async fn keep(
        &self,
        id: &str,
        source: &Source,
        plaintext_size: u64,
        plaintext_sha256: &str,
    ) -> Result<()> {
        let mut writer = self.store.writer(id).await?;
        let (mut pieces, reading) = read_in_pieces(source.clone());
        let mut failed = None;
        let mut done = 0_u64;
        while let Some(piece) = pieces.next().await {
            let written = match piece {
                Ok(piece) => {
                    let next = done.checked_add(piece.len() as u64);
                    match next {
                        Some(next) if next <= plaintext_size => {
                            done = next;
                            writer.push(&piece).await
                        }
                        _ => Err(invalid("chat.file.changed")),
                    }
                }
                Err(error) => Err(invalid(&error.to_string())),
            };
            if let Err(error) = written {
                failed = Some(error);
                break;
            }
        }
        // Without the pieces the reader stops at its next send.
        drop(pieces);
        let read = reading.await.map_err(|e| invalid(&e.to_string()))?;
        match (failed, read) {
            (None, Ok(sha256)) if sha256.eq_ignore_ascii_case(plaintext_sha256) => {
                writer.commit().await
            }
            (None, Ok(_)) => {
                writer.abort().await;
                Err(invalid("chat.file.changed"))
            }
            (Some(error), _) => {
                writer.abort().await;
                Err(error)
            }
            (None, Err(_)) => {
                writer.abort().await;
                Err(invalid("chat.file.unreadable"))
            }
        }
    }

    /// What the next upload signs with: the upload key of the password manager when one is set
    /// (FR-081), else a fresh key per file (research R12). A key that is set but cannot be read is
    /// no reason to upload with a fresh one: the server may take only registered keys, and the
    /// user chose this one.
    pub(super) async fn upload_signer(&self) -> Result<(Keys, Option<String>)> {
        let passwords = PasswordsService::new(self.db.clone());
        match upload_key::resolve(&passwords, &self.db).await? {
            Resolved::Unset => Ok((Keys::generate(), None)),
            Resolved::Ready(keys, entry) => Ok((keys, Some(entry))),
            Resolved::Missing => Err(invalid("chat.file.keyMissing")),
            Resolved::Syncing => Err(invalid("chat.file.keySyncing")),
        }
    }

    /// The upload key an entry holds now; `None` when the entry is gone or holds no key.
    pub(super) async fn key_of_entry(&self, entry: &str) -> Option<Keys> {
        let passwords = PasswordsService::new(self.db.clone());
        let item = passwords
            .read_secret_item(
                &upload_key::CALLER,
                &[Grant::new(GrantAction::ReadWrite, Scope::All)],
                entry.to_owned(),
            )
            .await
            .ok()?;
        upload_key::keys_of(&item)
    }
}

impl ChatFiles {
    /// Every device that will download the file: the recipient's and this vault's other ones
    /// (research R13), as a JSON list of device keys.
    pub(super) async fn expected_devices(&self, me: &Me, peer: &str) -> Result<String> {
        let (me, peer) = (me.clone(), peer.to_owned());
        let devices = self
            .db
            .read(move |r| {
                let mut devices = targets::of(r, &me, &peer)?.devices;
                devices.extend(targets::of(r, &me, &me.vault_hex)?.devices);
                // A note names the own vault as the peer: its devices are listed once.
                devices.sort_unstable();
                devices.dedup();
                Ok(devices)
            })
            .await?;
        let devices: Vec<String> = devices.iter().map(|device| hex(device)).collect();
        serde_json::to_string(&devices).map_err(|e| invalid(&e.to_string()))
    }
}
