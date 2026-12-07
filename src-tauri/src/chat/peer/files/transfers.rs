//! Moving chat files (spec 072 US3, FR-031 to FR-037, research R11–R14). Sending: every file is
//! encrypted and uploaded to the vault's Blossom-Server before the message is queued, and this
//! device keeps its own copy. Receiving: every device downloads a file itself, by itself up to its
//! limit (FR-036), on request above it. A download that was cut off (vault closed, app ended) starts
//! again when the vault opens next (FR-037). Where a file stands on this device is device-local
//! (`chat_attachment_files_no_sync`).

use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc;
use futures::SinkExt;
use haex_crdt::rusqlite::params;
use nostr::key::Keys;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::blossom::{BlossomError, Server};
use super::crypto::{self, FileKey, SealedFacts};
use super::store::ChatFileStore;
use crate::chat::peer::envelope::FileAttachment;
use crate::error::{HaexError, Result};
use crate::remote_storage::address::Resolver;
use crate::sync::keys::hex;
use crate::vault_gate::VaultDb;

mod download;
mod orphans;
mod sending;
mod upload;
mod viewing;

/// Due downloads are looked for this often even without a new message.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);
/// Progress of one transfer is reported at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const ORPHAN_ATTACHMENT_PREFIX: &str = "orphan-cleanup:";

/// The event the window hears transfers by (`chat-transfer`).
pub const TRANSFER_EVENT: &str = "chat-transfer";

/// Where a transfer of an attachment stands, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub attachment_id: String,
    /// `down`; an upload reports no progress yet: the message does not exist for the window until
    /// it is queued, so there is nothing to show it on (`ponytail:`).
    pub direction: &'static str,
    pub state: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub error: Option<String>,
}

/// Where the bytes of a file to send come from. Sending reads them more than once (the hash is
/// needed before the upload), so every pass opens the source again; nothing holds the file.
#[derive(Clone)]
pub struct Source(Arc<dyn Fn() -> Result<Box<dyn Read + Send>> + Send + Sync>);

impl Source {
    /// Bytes that are in memory, such as a long text.
    pub fn bytes(bytes: Vec<u8>) -> Self {
        let bytes: Arc<[u8]> = bytes.into();
        Self(Arc::new(move || {
            Ok(Box::new(Cursor::new(Arc::clone(&bytes))) as Box<dyn Read + Send>)
        }))
    }

    /// A file that `open` opens for reading, once for every pass.
    pub fn opened_by(
        open: impl Fn() -> Result<Box<dyn Read + Send>> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(open))
    }

    fn open(&self) -> Result<Box<dyn Read + Send>> {
        (self.0)()
    }
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Source(..)")
    }
}

/// A file the user picked to send.
#[derive(Debug, Clone)]
pub struct Picked {
    pub name: String,
    pub mime: String,
    pub source: Source,
    /// The file is the full text of the message (research R2), not an attachment of the user.
    pub inline: bool,
}

impl Picked {
    /// A file whose bytes are in memory.
    pub fn in_memory(name: &str, mime: &str, bytes: Vec<u8>, inline: bool) -> Self {
        Self {
            name: name.to_owned(),
            mime: mime.to_owned(),
            source: Source::bytes(bytes),
            inline,
        }
    }
}

/// The bound of the files of one message together (FR-034).
pub const MAX_MESSAGE_PLAINTEXT: u64 = crypto::MAX_PLAINTEXT;

/// What a message may still take after `total` bytes of files.
pub fn remaining_message_limit(total: u64) -> Result<u64> {
    MAX_MESSAGE_PLAINTEXT
        .checked_sub(total)
        .ok_or_else(|| invalid("chat.file.tooLarge"))
}

/// The files of the open vault on this device.
pub struct ChatFiles {
    pub db: VaultDb,
    pub store: ChatFileStore,
    pub resolver: Arc<dyn Resolver>,
    pub progress: Option<Arc<dyn Fn(Progress) + Send + Sync>>,
    /// A message with attachments arrived, or the user asked for a download.
    pub wake: Notify,
    /// This device's `vault_device_uuid`, for its download limit.
    pub device: Uuid,
}

impl std::fmt::Debug for ChatFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatFiles").finish_non_exhaustive()
    }
}

/// A file that was read once to learn its size and hashes; it still has to be uploaded.
struct Prepared {
    file: Picked,
    key: FileKey,
    facts: SealedFacts,
}

/// An uploaded file: what the message carries and what this device keeps.
struct Uploaded {
    attachment: FileAttachment,
    signer: Keys,
    /// The password-manager entry of the upload key when the blob was signed with it (FR-081);
    /// then the blob row keeps this id and no secret.
    key_entry: Option<String>,
    source: Source,
}

impl ChatFiles {}

/// Where a file stands on this device.
fn set_state(
    tx: &mut haex_crdt::CrdtTransaction<'_>,
    attachment_id: &str,
    state: &str,
    bytes_done: u64,
    error: Option<&str>,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO chat_attachment_files_no_sync (attachment_id, state, bytes_done, error, \
           updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT (attachment_id) DO UPDATE SET state = excluded.state, \
           bytes_done = excluded.bytes_done, error = excluded.error, updated_at = excluded.updated_at",
        params![
            attachment_id,
            state,
            i64::try_from(bytes_done).unwrap_or(i64::MAX),
            error,
            now
        ],
    )?;
    Ok(())
}

/// Why a download did not end in a stored file.
enum Receive {
    /// The blob is no longer on the server.
    Gone,
    Blossom(BlossomError),
    /// A hash or a segment did not check out.
    Damaged(HaexError),
    /// This device could not keep the file.
    Store(HaexError),
}

impl From<BlossomError> for Receive {
    fn from(error: BlossomError) -> Self {
        match error {
            BlossomError::Gone => Self::Gone,
            // The blob is not the one the message named: damaged, not a network matter.
            BlossomError::Mismatch => Self::Damaged(invalid("chat.file.damaged")),
            other => Self::Blossom(other),
        }
    }
}

/// Seals `source` into `sender` piece by piece and checks that it comes out as `expected` did. A
/// failure is also put into the stream, so that the upload breaks instead of ending as if it were
/// complete.
fn seal_into(
    source: &Source,
    key: &FileKey,
    expected: &SealedFacts,
    mut sender: mpsc::Sender<io::Result<Vec<u8>>>,
) -> Result<()> {
    let outcome = source.open().and_then(|reader| {
        crypto::seal_stream(key, reader, |piece| {
            futures::executor::block_on(sender.send(Ok(piece.to_vec()))).map_err(|_| aborted())
        })
    });
    let failure = match outcome {
        Ok(again) if &again == expected => return Ok(()),
        Ok(_) => invalid("chat.file.changed"),
        Err(error) => error,
    };
    if !is_aborted(&failure) {
        let _ =
            futures::executor::block_on(sender.send(Err(io::Error::other(failure.to_string()))));
    }
    Err(failure)
}

/// Reads `source` on a blocking thread and answers its bytes in pieces; the handle answers the
/// SHA-256 of what was read. A reader whose pieces are not taken any more stops.
fn read_in_pieces(
    source: Source,
) -> (
    mpsc::Receiver<io::Result<Vec<u8>>>,
    JoinHandle<Result<String>>,
) {
    let (mut sender, receiver) = mpsc::channel::<io::Result<Vec<u8>>>(2);
    let reading = tokio::task::spawn_blocking(move || {
        let mut reader = source.open()?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0; crypto::SEGMENT];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = futures::executor::block_on(
                        sender.send(Err(io::Error::new(error.kind(), error.to_string()))),
                    );
                    return Err(invalid("chat.file.unreadable"));
                }
            };
            hasher.update(&buf[..n]);
            futures::executor::block_on(sender.send(Ok(buf[..n].to_vec())))
                .map_err(|_| aborted())?;
        }
        Ok(hex(&hasher.finalize()))
    });
    (receiver, reading)
}

/// The consumer of a stream is gone, so reading it further is pointless.
fn aborted() -> HaexError {
    invalid("chat.file.aborted")
}

fn is_aborted(error: &HaexError) -> bool {
    matches!(error, HaexError::InvalidInput { reason } if reason == "chat.file.aborted")
}

/// The server's address as the blob rows keep it, to delete there later.
fn server_address(server: &Server) -> String {
    server.address().to_owned()
}

fn blossom_error(error: BlossomError) -> HaexError {
    let reason = match &error {
        BlossomError::Refused {
            reason: Some(reason),
            ..
        } => format!("{}|{reason}", error.code()),
        _ => error.code(),
    };
    HaexError::InvalidInput { reason }
}

/// The secret a blob row keeps for its signer: none for the upload key, whose only copy is in the
/// password manager (FR-081).
fn secret_of(signer: &Keys, key_entry: Option<&str>) -> Option<Vec<u8>> {
    key_entry
        .is_none()
        .then(|| signer.secret_key().to_secret_bytes().to_vec())
}

fn invalid(reason: &str) -> HaexError {
    HaexError::InvalidInput {
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
#[path = "transfers_tests.rs"]
mod tests;
