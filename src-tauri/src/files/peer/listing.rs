//! What a listing another device answers becomes for the storage seam: its entry names are that
//! device's, so none may name more than one entry of the listed folder.

use crate::files::local::edit::is_path_part;
use crate::files::peer::client::PeerLink;
use crate::files::peer::store::storage_error_of;
use crate::files::peer::wire::{read_head, Caller, Op, Reply, WireEntry, WireKind, LIST_PARTS};
use crate::passwords::clock::format_millis;
use crate::remote_storage::{DirListing, ObjectInfo, StorageError};

impl PeerLink {
    /// At most `max` entries of the folder `path`: in parts where the serving device has
    /// [`LIST_PARTS`], else in the one head of the first version.
    pub(super) async fn list_entries(
        &self,
        caller: Caller,
        share: Option<String>,
        path: String,
        max: u32,
    ) -> Result<Vec<WireEntry>, StorageError> {
        let in_parts = self.features & LIST_PARTS != 0;
        let op = if in_parts {
            Op::ListDirParts { share, path, max }
        } else {
            Op::ListDir { share, path, max }
        };
        let (mut reply, mut recv) = self.ask(caller, op).await?;
        let mut entries = Vec::new();
        loop {
            match reply {
                Reply::Entries(all) if !in_parts => return Ok(all),
                // No more than asked for, and no part that adds nothing: a listing always ends.
                Reply::EntriesPart(part)
                    if in_parts
                        && !part.is_empty()
                        && entries.len() + part.len() <= max as usize =>
                {
                    entries.extend(part)
                }
                Reply::Done if in_parts => return Ok(entries),
                Reply::Failed(code) => return Err(storage_error_of(code)),
                _ => return Err(StorageError::Protocol),
            }
            reply = read_head(&mut recv)
                .await
                .map_err(|_| StorageError::Network)?;
        }
    }
}

/// The listing of the folder `prefix` from `entries`. A name that is merely not portable stays, so
/// the file can be read, renamed and deleted; every write checks its target's name.
pub(super) fn listing_of(prefix: &str, entries: &[WireEntry]) -> Result<DirListing, StorageError> {
    let mut listing = DirListing::default();
    for entry in entries {
        if !is_path_part(&entry.name) {
            return Err(StorageError::Protocol);
        }
        match entry.kind {
            WireKind::File => listing.objects.push(info_of(prefix, entry)),
            WireKind::Folder => listing.prefixes.push(format!("{prefix}{}/", entry.name)),
        }
    }
    Ok(listing)
}

fn info_of(prefix: &str, entry: &WireEntry) -> ObjectInfo {
    ObjectInfo {
        key: format!("{prefix}{}", entry.name),
        size: entry.size,
        last_modified: format_millis(entry.modified_ms.unwrap_or(0)),
        etag: entry.etag.clone(),
    }
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
