//! A serving device's entry names never leave the listed folder.

use super::listing_of;
use crate::files::peer::wire::{WireEntry, WireKind};
use crate::remote_storage::StorageError;

fn entry(name: &str, kind: WireKind) -> WireEntry {
    WireEntry {
        name: name.to_owned(),
        kind,
        size: 1,
        modified_ms: None,
        etag: String::new(),
    }
}

#[test]
fn a_name_that_cannot_be_one_name_refuses_the_listing() {
    for name in ["", ".", "..", "../../x.desktop", "a/b", "a\0b"] {
        for kind in [WireKind::File, WireKind::Folder] {
            assert!(
                matches!(
                    listing_of("Fotos/", &[entry(name, kind)]),
                    Err(StorageError::Protocol)
                ),
                "{name:?}"
            );
        }
    }
}

#[test]
fn a_name_that_is_merely_not_portable_stays() {
    for name in ["NUL.txt", "a:b", r"a\b", "C:", "x."] {
        let listing = listing_of("Fotos/", &[entry(name, WireKind::File)]).expect(name);
        assert_eq!(listing.objects[0].key, format!("Fotos/{name}"));
    }
}
