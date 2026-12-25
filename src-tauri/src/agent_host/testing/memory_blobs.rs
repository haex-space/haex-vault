//! A blob server in memory (contracts/seams.md, "Blob store"): it records every `put` and
//! `delete`, serves the bytes for a url, and can be told to fail the next calls or to hold every
//! `put` until the test releases it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::Semaphore;

use crate::agent_host::host::blobs::{BlobError, BlobStore};
use crate::agent_host::host::hxcf::sha256_hex;
use crate::locks::lock_or_recover;

const URL_BASE: &str = "https://blobs.test/";

#[derive(Default)]
pub(crate) struct InMemoryBlobStore {
    place: Mutex<String>,
    url_base: Mutex<String>,
    /// The files on the server by place and hash.
    files: Mutex<HashMap<(String, String), Vec<u8>>>,
    puts: Mutex<Vec<String>>,
    deletes: Mutex<Vec<String>>,
    failing_puts: AtomicUsize,
    failing_deletes: AtomicUsize,
    /// While set, a `put` waits for a permit.
    hold: Mutex<Option<Arc<Semaphore>>>,
}

impl InMemoryBlobStore {
    pub(crate) fn new() -> Arc<Self> {
        let store = Self::default();
        *lock_or_recover(&store.place) = "server-a".to_owned();
        *lock_or_recover(&store.url_base) = URL_BASE.to_owned();
        Arc::new(store)
    }

    pub(crate) fn set_url_base(&self, url_base: &str) {
        *lock_or_recover(&self.url_base) = url_base.to_owned();
    }

    /// Where the next file goes.
    pub(crate) fn set_place(&self, place: &str) {
        *lock_or_recover(&self.place) = place.to_owned();
    }

    /// The hash of every `put` so far, in order, also of those that failed or wait.
    pub(crate) fn puts(&self) -> Vec<String> {
        lock_or_recover(&self.puts).clone()
    }

    /// The hash of every `delete` so far, in order.
    pub(crate) fn deletes(&self) -> Vec<String> {
        lock_or_recover(&self.deletes).clone()
    }

    /// The files on the server.
    pub(crate) fn stored(&self) -> usize {
        lock_or_recover(&self.files).len()
    }

    /// The bytes behind a url the server gave, if the file is still there.
    pub(crate) fn download(&self, url: &str) -> Option<Vec<u8>> {
        let sha256 = url.rsplit('/').next()?;
        lock_or_recover(&self.files)
            .iter()
            .find(|((_, hash), _)| hash == sha256)
            .map(|(_, bytes)| bytes.clone())
    }

    /// The next `n` calls of `put` fail.
    pub(crate) fn fail_puts(&self, n: usize) {
        self.failing_puts.store(n, Ordering::SeqCst);
    }

    /// The next `n` calls of `delete` fail.
    pub(crate) fn fail_deletes(&self, n: usize) {
        self.failing_deletes.store(n, Ordering::SeqCst);
    }

    /// Every `put` from now on waits until [`Self::release_puts`].
    pub(crate) fn hold_puts(&self) {
        *lock_or_recover(&self.hold) = Some(Arc::new(Semaphore::new(0)));
    }

    /// Lets every waiting and later `put` go on.
    pub(crate) fn release_puts(&self) {
        if let Some(hold) = lock_or_recover(&self.hold).take() {
            hold.add_permits(Semaphore::MAX_PERMITS / 2);
        }
    }

    fn take_failure(counter: &AtomicUsize) -> bool {
        counter
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }
}

#[async_trait]
impl BlobStore for InMemoryBlobStore {
    fn place(&self) -> String {
        lock_or_recover(&self.place).clone()
    }

    async fn put(
        &self,
        place: &str,
        sha256: &str,
        ciphertext: Vec<u8>,
    ) -> Result<String, BlobError> {
        lock_or_recover(&self.puts).push(sha256.to_owned());
        let hold = lock_or_recover(&self.hold).clone();
        if let Some(hold) = hold {
            let _permit = hold.acquire().await.map_err(|_| BlobError::Unavailable)?;
        }
        if Self::take_failure(&self.failing_puts) {
            return Err(BlobError::Unavailable);
        }
        if sha256_hex(&ciphertext) != sha256 {
            return Err(BlobError::Refused("the hash does not match".to_owned()));
        }
        lock_or_recover(&self.files).insert((place.to_owned(), sha256.to_owned()), ciphertext);
        let base = lock_or_recover(&self.url_base);
        let separator = if base.ends_with('/') { "" } else { "/" };
        Ok(format!("{base}{separator}{sha256}"))
    }

    async fn delete(&self, place: &str, sha256: &str) -> Result<(), BlobError> {
        lock_or_recover(&self.deletes).push(sha256.to_owned());
        if Self::take_failure(&self.failing_deletes) {
            return Err(BlobError::Unavailable);
        }
        lock_or_recover(&self.files).remove(&(place.to_owned(), sha256.to_owned()));
        Ok(())
    }
}

#[cfg(test)]
#[path = "memory_blobs_tests.rs"]
mod tests;
