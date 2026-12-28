// The tests set permissions and read files directly.
#![allow(clippy::disallowed_methods)]

use std::path::Path;
// Only the folder-watch tests wait on a deadline, and they do not exist on mobile.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::time::{Duration, Instant};

// Only the save-files tests encode data, and they do not exist on mobile.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use base64::Engine;
use serde_json::Value;

use super::test_support::setup;
use super::*;
use crate::extensions::bridge::dispatch::{call, Emit};
use crate::files::test_support::ignores_case;

#[path = "fs_access_tests.rs"]
mod access;
#[path = "fs_dialogs_and_opening_tests.rs"]
mod dialogs_and_opening;
#[path = "fs_names_tests.rs"]
mod names;
#[path = "fs_saving_files_tests.rs"]
mod saving_files;
#[path = "fs_viewer_tests.rs"]
mod viewer;
#[path = "fs_watches_tests.rs"]
mod watches;

fn code(outcome: Result<Value, BridgeError>) -> u16 {
    outcome.unwrap_err().code.as_u16()
}

fn read(ctx: &CallContext, path: &Path) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_read_file",
        &json!({ "path": path.to_string_lossy() }),
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn save_files(ctx: &CallContext, files: Value) -> Result<Value, BridgeError> {
    call(
        ctx,
        "extension_filesystem_save_files",
        &json!({ "files": files }),
    )
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Two names of the source that are one file at the target: the second would overwrite what the copy
/// just wrote. A hard link stands for the target that ignores case.
#[test]
fn a_copy_never_overwrites_what_it_wrote_under_another_spelling() {
    let s = setup();
    let ctx = s.frame("good-notes-like.xt");
    s.grant(&ctx, "readWrite", &s.root);
    let (from, to) = (s.root.join("from"), s.root.join("to"));
    for folder in [&from, &to] {
        std::fs::create_dir(folder).unwrap();
    }
    if ignores_case(&from) {
        return;
    }
    std::fs::write(from.join("Foto.jpg"), "a").unwrap();
    std::fs::write(from.join("foto.jpg"), "b").unwrap();
    let copy = json!({ "from": from.to_string_lossy(), "to": to.to_string_lossy() });

    // Where both names have a place of their own, a repeated copy replaces each file.
    for _ in 0..2 {
        call(&ctx, "extension_filesystem_copy", &copy).unwrap();
        assert_eq!(std::fs::read(to.join("Foto.jpg")).unwrap(), b"a");
        assert_eq!(std::fs::read(to.join("foto.jpg")).unwrap(), b"b");
    }

    std::fs::remove_file(to.join("foto.jpg")).unwrap();
    std::fs::hard_link(to.join("Foto.jpg"), to.join("foto.jpg")).unwrap();
    assert!(call(&ctx, "extension_filesystem_copy", &copy).is_err());
}
