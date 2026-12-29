//! A failed database write must not leave the only refreshed token in the disposable run
//! folder. A recovery record is readable only with the precise prior credential in the vault.
//! A reconnect or sign-out invalidates it. The next run commits it before starting Codex.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chacha20poly1305::{aead::Aead, KeyInit, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::CredentialStore;

const MAX_RECORD: u64 = 4 * 1024 * 1024;

fn location(home: &Path, id: Uuid, prior: &[u8]) -> PathBuf {
    let fingerprint = crate::sync::keys::hex(&Sha256::digest(prior));
    home.join(format!(".codex-refresh-{id}-{fingerprint}"))
}

fn cipher(id: Uuid, prior: &[u8]) -> XChaCha20Poly1305 {
    let mut key = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(id.as_bytes()), prior)
        .expand(b"haex/codex-refresh/v1", key.as_mut())
        .expect("fixed key length");
    XChaCha20Poly1305::new((&*key).into())
}

pub(super) fn save(home: &Path, id: Uuid, prior: &[u8], refreshed: &[u8]) -> io::Result<()> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|_| io::Error::other("random source unavailable"))?;
    let encrypted = cipher(id, prior)
        .encrypt(XNonce::from_slice(&nonce), refreshed)
        .map_err(|_| io::Error::other("cannot seal credential"))?;
    if encrypted.len() + nonce.len() > MAX_RECORD as usize {
        return Err(io::Error::other("credential too large"));
    }
    let mut file = tempfile::NamedTempFile::new_in(home)?;
    file.write_all(&nonce)?;
    file.write_all(&encrypted)?;
    file.as_file().sync_all()?;
    file.persist(location(home, id, prior))
        .map_err(|error| error.error)?;
    Ok(())
}

pub(super) async fn recover(
    home: &Path,
    store: &CredentialStore,
    prior: Vec<u8>,
) -> Result<Vec<u8>, ()> {
    let id = store.provider_id;
    let path = location(home, id, &prior);
    let mut bytes = Vec::new();
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(prior),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_RECORD => {}
        _ => return Err(()),
    }
    std::fs::File::open(&path)
        .map_err(|_| ())?
        .take(MAX_RECORD + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let Some((nonce, encrypted)) = bytes.split_at_checked(24) else {
        return Err(());
    };
    let refreshed = cipher(id, &prior)
        .decrypt(XNonce::from_slice(nonce), encrypted)
        .map_err(|_| ())?;
    let next = refreshed.clone();
    let changed = store
        .database
        .write(move |tx| crate::storage::providers::replace_credentials(tx, id, &prior, &next))
        .await
        .map_err(|_| ())?;
    if changed != 1 {
        return Err(());
    }
    let _ = std::fs::remove_file(path);
    Ok(refreshed)
}
