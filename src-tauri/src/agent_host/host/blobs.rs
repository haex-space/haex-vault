//! Outputs fetched as files (contracts/protocol.md, "Outputs"; contracts/seams.md, "Blob store"):
//! the seam to the server, the upload that starts when an output is fetched, the fetches waiting
//! for it, and the deletion 24 hours after the first upload attempt.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::Notify;

use super::hxcf::{self, FileKey};
use super::log::{self, LogOutcome};
use super::output_store::OutputFile;
use super::results::{self, Answer};
use super::store::{Store, StoreError};
use crate::agent_host::protocol::envelope::{Outcome, Reason};
use crate::agent_host::protocol::limits::FILE_LIFETIME_MS;
use crate::agent_host::protocol::seal::{PeerKey, Seal};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlobError {
    #[error("the blob server cannot be reached")]
    Unavailable,
    #[error("the blob server refused the file: {0}")]
    Refused(String),
}

/// Where output files go. The host core encrypts before `put`; the seam never sees a key.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Where the next file goes, e.g. a server; stored with the output before its upload.
    fn place(&self) -> String;
    /// Uploads `ciphertext`, whose lower-case hex SHA-256 is `sha256`; the file's url.
    async fn put(
        &self,
        place: &str,
        sha256: &str,
        ciphertext: Vec<u8>,
    ) -> Result<String, BlobError>;
    /// Deletes the file `sha256` at `place`; a file that is not there is no error.
    async fn delete(&self, place: &str, sha256: &str) -> Result<(), BlobError>;
}

/// A fetch waiting for an upload: its log row and who gets the result about which nonce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiter {
    pub log_id: i64,
    pub sender: PeerKey,
    pub nonce: String,
}

/// The `data` of an `output` result that names a file.
pub fn file_data(size: u64, cut: bool, file: &OutputFile, url: &str) -> Value {
    let mut data = json!({
        "size": size,
        "sha256": file.plain_sha256,
        "file": { "url": url, "sha256": file.sha256, "key": hxcf::hex(&file.key.key) },
    });
    if cut {
        data["truncated"] = Value::Bool(true);
    }
    data
}

/// Whether a file whose first upload attempt began at `since` may still be handed out at `now`.
pub fn is_current(since: i64, now: i64) -> bool {
    now.saturating_sub(since) < FILE_LIFETIME_MS
}

type Key = (String, String);

/// The uploads of one host and the fetches waiting for them.
pub struct Blobs {
    store: Arc<Store>,
    seal: Arc<dyn Seal>,
    server: Arc<dyn BlobStore>,
    /// Told after every commit that adds an outbox row.
    wake: Arc<Notify>,
    /// The outputs whose upload runs, with the fetches waiting for it (in memory: after a restart
    /// the recovery refuses them).
    running: Mutex<HashMap<Key, Vec<Waiter>>>,
}

impl Blobs {
    pub fn new(
        store: Arc<Store>,
        seal: Arc<dyn Seal>,
        server: Arc<dyn BlobStore>,
        wake: Arc<Notify>,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            seal,
            server,
            wake,
            running: Mutex::new(HashMap::new()),
        })
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<Key, Vec<Waiter>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a fetch of an output to its upload, and starts the upload unless it runs already.
    pub fn fetch(self: &Arc<Self>, session_id: &str, output_id: &str, waiter: Waiter) {
        let key = (session_id.to_owned(), output_id.to_owned());
        {
            let mut running = self.running();
            if let Some(waiting) = running.get_mut(&key) {
                waiting.push(waiter);
                return;
            }
            running.insert(key.clone(), vec![waiter]);
        }
        let this = Arc::clone(self);
        tokio::spawn(async move { this.upload(key).await });
    }

    async fn upload(&self, key: Key) {
        let uploaded = self.try_upload(&key.0, &key.1).await;
        if let Err(error) = &uploaded {
            ::log::warn!("agent host: an output could not be uploaded: {error}");
        }
        // The fetches are taken and answered under the lock, so that none joins an upload whose
        // results were already appended.
        let mut running = self.running();
        let waiting = running.remove(&key).unwrap_or_default();
        let result_fits = match &uploaded {
            Ok((_, _, data)) => match waiting.iter().try_fold(true, |fits, waiter| {
                if fits {
                    results::output_fits(&waiter.nonce, data)
                } else {
                    Ok(false)
                }
            }) {
                Ok(fits) => fits,
                Err(error) => {
                    ::log::warn!("agent host: an output result did not fit: {error}");
                    false
                }
            },
            Err(_) => false,
        };
        let answered = self.store.transaction(|tx| {
            let (outcome, reason, data) = match &uploaded {
                Ok((sha256, url, data))
                    if result_fits && tx.set_output_url(&key.0, &key.1, sha256, url)? =>
                {
                    (Outcome::Accepted, None, Some(data.clone()))
                }
                _ => (Outcome::Refused, Some(Reason::BlobUnavailable), None),
            };
            let now = tx.time_high_water_ms()?;
            for waiter in &waiting {
                let answer = Answer {
                    of: &waiter.nonce,
                    outcome,
                    reason,
                    data: data.clone(),
                };
                results::append(
                    tx,
                    self.seal.as_ref(),
                    &waiter.sender,
                    "output",
                    answer,
                    now,
                )?;
                let logged = match outcome {
                    Outcome::Accepted => LogOutcome::Accepted,
                    Outcome::Refused => LogOutcome::Refused,
                };
                log::settle_with(tx, waiter.log_id, logged, reason)?;
            }
            Ok(())
        });
        drop(running);
        match answered {
            Ok(()) => self.wake.notify_one(),
            // The fetches stay `accepted-pending`; a restart refuses them (T049), and the file
            // stays known by its hash, so the deletion still finds it.
            Err(error) => {
                ::log::error!("agent host: the results of an upload were not stored: {error}")
            }
        }
    }

    /// Encrypts and uploads an output, or redoes an upload with the key it was begun with; the
    /// ciphertext hash, the url and the `data` of the result.
    async fn try_upload(
        &self,
        session_id: &str,
        output_id: &str,
    ) -> Result<(String, String, Value), UploadError> {
        let (size, cut, file, data, now) = self.store.transaction(|tx| {
            let (size, cut, file) = tx
                .output_meta(session_id, output_id)?
                .ok_or(StoreError::Corrupt("an output to upload does not exist"))?;
            Ok((
                size,
                cut,
                file,
                tx.output_data(session_id, output_id)?,
                tx.time_high_water_ms()?,
            ))
        })?;
        let mut data = Some(data);
        let mut ciphertext = None;
        let file = match file {
            Some(file) if is_current(file.since, now) => file,
            stale => {
                if let Some(old) = stale {
                    self.server.delete(&old.place, &old.sha256).await?;
                    self.store.transaction(|tx| {
                        tx.clear_output_file(session_id, output_id, &old.sha256)
                    })?;
                }
                let key = FileKey::generate()?;
                let (encrypted, sha256, plain_sha256) = encrypt_output(
                    key.clone(),
                    data.take().expect("output data is present"),
                    true,
                )
                .await?;
                let file = OutputFile {
                    sha256,
                    plain_sha256: plain_sha256.expect("requested plaintext hash"),
                    key,
                    place: self.server.place(),
                    url: None,
                    since: now,
                };
                self.store
                    .transaction(|tx| tx.set_output_file(session_id, output_id, &file))?;
                ciphertext = Some(encrypted);
                file
            }
        };
        let url = match &file.url {
            Some(url) => url.clone(),
            None => {
                let ciphertext = match ciphertext {
                    Some(ciphertext) => ciphertext,
                    None => {
                        let (ciphertext, sha256, _) = encrypt_output(
                            file.key.clone(),
                            data.take().expect("output data is present"),
                            false,
                        )
                        .await?;
                        if sha256 != file.sha256 {
                            return Err(
                                StoreError::Corrupt("a redone upload gives another file").into()
                            );
                        }
                        ciphertext
                    }
                };
                self.server
                    .put(&file.place, &file.sha256, ciphertext)
                    .await?
            }
        };
        let data = file_data(size, cut, &file, &url);
        Ok((file.sha256, url, data))
    }

    /// Deletes every file whose first upload attempt began 24 hours ago or earlier and whose upload
    /// is not running, and forgets it; a failed delete stays for the next call. How many it deleted.
    /// The host calls it from its tick, apart from the clock and prune work.
    pub async fn sweep(&self) -> Result<usize, StoreError> {
        let now = self.store.time_high_water_ms()?;
        let due = self.store.transaction(|tx| {
            tx.filed_outputs_since_before(now.saturating_sub(FILE_LIFETIME_MS))
        })?;
        let mut deleted = 0;
        for filed in due {
            let key = (filed.session_id.clone(), filed.output_id.clone());
            if self.running().contains_key(&key) {
                continue;
            }
            match self
                .server
                .delete(&filed.file.place, &filed.file.sha256)
                .await
            {
                Ok(()) => {
                    self.store.transaction(|tx| {
                        tx.clear_output_file(
                            &filed.session_id,
                            &filed.output_id,
                            &filed.file.sha256,
                        )
                    })?;
                    deleted += 1;
                }
                Err(error) => ::log::warn!("agent host: an output file was not deleted: {error}"),
            }
        }
        Ok(deleted)
    }
}

/// Encrypts and hashes an output off the async executor; a fresh file also needs its plaintext hash.
async fn encrypt_output(
    file: FileKey,
    plaintext: Vec<u8>,
    hash_plaintext: bool,
) -> Result<(Vec<u8>, String, Option<String>), UploadError> {
    tokio::task::spawn_blocking(move || {
        let ciphertext = hxcf::encrypt(&file, &plaintext)?;
        let sha256 = hxcf::sha256_hex(&ciphertext);
        let plain_sha256 = hash_plaintext.then(|| hxcf::sha256_hex(&plaintext));
        Ok((ciphertext, sha256, plain_sha256))
    })
    .await?
}

#[derive(Debug, thiserror::Error)]
enum UploadError {
    #[error(transparent)]
    Blob(#[from] BlobError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Join(#[from] tokio::task::JoinError),
}
