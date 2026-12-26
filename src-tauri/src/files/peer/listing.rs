//! What a listing another device answers becomes for the storage seam: its entry names are that
//! device's, so none may name more than one entry of the listed folder.

use crate::files::local::edit::is_path_part;
use crate::files::peer::wire::{WireEntry, WireKind};
use crate::passwords::clock::format_millis;
use crate::remote_storage::{DirListing, ObjectInfo, StorageError};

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
