//! The pure subtrees of the host core import nothing of the app (research R1). Without this the
//! headless host of a later step could not lift them into a crate of their own.

use std::fs;
use std::path::{Path, PathBuf};

const PURE_DIRS: [&str; 3] = ["protocol", "host", "controller"];

/// What in `source` ties it to the app: Tauri, any `crate::` path outside `agent_host`, any
/// relative path that escapes `agent_host`, and any `haex_crdt::` path other than its `rusqlite`
/// re-export (the store's, research R5).
fn violations(source: &str, module_depth: usize) -> Vec<String> {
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
            let allowed = if let Some(group) = rest.strip_prefix('{') {
                group.split_once('}').is_some_and(|(items, _)| {
                    items.split(',').all(|item| {
                        item.trim()
                            .split([':', ' ', '{'])
                            .next()
                            .is_some_and(|path| path == "agent_host")
                    })
                })
            } else {
                rest.starts_with("agent_host::") || rest.starts_with("agent_host,")
            };
            if !allowed {
                found.push(format!("line {at}: a crate path outside agent_host"));
            }
        }
        let mut rest = code;
        while let Some(i) = rest.find("super::") {
            rest = &rest[i..];
            let levels = rest
                .match_indices("super::")
                .take_while(|(offset, _)| *offset == 0 || rest[..*offset].ends_with("::"))
                .count();
            if levels >= module_depth {
                found.push(format!("line {at}: a relative path outside agent_host"));
            }
            rest = &rest["super::".len()..];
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

fn module_depth(file: &Path) -> usize {
    let relative = file
        .strip_prefix(root())
        .expect("source is under agent_host");
    let components = relative.components().count();
    if relative.file_name().is_some_and(|name| name == "mod.rs") {
        components.saturating_sub(1)
    } else {
        components
    }
}

#[test]
fn the_pure_subtrees_import_nothing_of_the_app() {
    let mut problems = Vec::new();
    for dir in PURE_DIRS {
        let files = sources(&root().join(dir));
        assert!(!files.is_empty(), "no sources found under agent_host/{dir}");
        for file in files {
            let text = fs::read_to_string(&file).expect("read a source file");
            for problem in violations(&text, module_depth(&file)) {
                problems.push(format!("{}: {problem}", file.display()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scanner_flags_each_kind_of_import() {
    assert_eq!(violations("use tauri::State;", 1).len(), 1);
    assert_eq!(violations("use crate::chat::peer::wrap;", 1).len(), 1);
    assert_eq!(violations("use crate::{chat, sync};", 1).len(), 1);
    assert_eq!(violations("use haex_crdt::CrdtTransaction;", 1).len(), 1);
    assert_eq!(
        violations("let a = crate::sync::x(crate::state::y());", 1).len(),
        2
    );
    assert_eq!(
        violations("use crate::{agent_host::protocol::Clock};", 1).len(),
        0
    );
    assert_eq!(
        violations("use crate::{agent_host::protocol::Clock, sync::x};", 1).len(),
        1
    );
    assert_eq!(violations("use super::super as app;", 1).len(), 1);
    assert_eq!(violations("use super::protocol::Clock;", 2).len(), 0);
}

#[test]
fn the_scanner_lets_the_allowed_imports_pass() {
    assert!(violations("use crate::agent_host::protocol::Clock;", 1).is_empty());
    assert!(violations("use haex_crdt::rusqlite::Connection;", 1).is_empty());
    assert!(violations("use std::sync::Arc;", 1).is_empty());
    assert!(violations("// use tauri::State;", 1).is_empty());
    assert!(violations("    /// see crate::chat for the other design", 1).is_empty());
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
