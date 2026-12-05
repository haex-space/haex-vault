//! The pure subtrees of the host core import nothing of the app (research R1). Without this the
//! headless host of a later step could not lift them into a crate of their own.

use std::fs;
use std::path::{Path, PathBuf};

const PURE_DIRS: [&str; 3] = ["protocol", "host", "controller"];

/// What in `source` ties it to the app: Tauri, any `crate::` path outside `agent_host`, and any
/// `haex_crdt::` path other than its `rusqlite` re-export (the store's, research R5).
fn violations(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        let at = index + 1;
        if code.contains("tauri::") {
            found.push(format!("line {at}: tauri"));
        }
        let mut rest = code;
        while let Some(i) = rest.find("crate::") {
            rest = &rest[i + "crate::".len()..];
            if !rest.starts_with("agent_host") {
                found.push(format!("line {at}: a crate path outside agent_host"));
            }
        }
        let mut rest = code;
        while let Some(i) = rest.find("haex_crdt::") {
            rest = &rest[i + "haex_crdt::".len()..];
            if !rest.starts_with("rusqlite") {
                found.push(format!("line {at}: haex_crdt other than rusqlite"));
            }
        }
    }
    found
}

/// The production sources of a subtree: every `.rs` file that is not a `*_tests.rs` file.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(sources(&path));
        } else if path.extension().is_some_and(|e| e == "rs")
            && !path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with("_tests.rs"))
        {
            files.push(path);
        }
    }
    files
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_host")
}

#[test]
fn the_pure_subtrees_import_nothing_of_the_app() {
    let mut problems = Vec::new();
    for dir in PURE_DIRS {
        let files = sources(&root().join(dir));
        assert!(!files.is_empty(), "no sources found under agent_host/{dir}");
        for file in files {
            let text = fs::read_to_string(&file).expect("read a source file");
            for problem in violations(&text) {
                problems.push(format!("{}: {problem}", file.display()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scanner_flags_each_kind_of_import() {
    assert_eq!(violations("use tauri::State;").len(), 1);
    assert_eq!(violations("use crate::chat::peer::wrap;").len(), 1);
    assert_eq!(violations("use crate::{chat, sync};").len(), 1);
    assert_eq!(violations("use haex_crdt::CrdtTransaction;").len(), 1);
    assert_eq!(
        violations("let a = crate::sync::x(crate::state::y());").len(),
        2
    );
}

#[test]
fn the_scanner_lets_the_allowed_imports_pass() {
    assert!(violations("use crate::agent_host::protocol::Clock;").is_empty());
    assert!(violations("use haex_crdt::rusqlite::Connection;").is_empty());
    assert!(violations("use std::sync::Arc;").is_empty());
    assert!(violations("// use tauri::State;").is_empty());
    assert!(violations("    /// see crate::chat for the other design").is_empty());
}

#[test]
fn the_scan_finds_the_sources_of_each_subtree() {
    for dir in PURE_DIRS {
        assert!(
            sources(&root().join(dir))
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == "mod.rs")),
            "agent_host/{dir}/mod.rs not found"
        );
    }
}
