//! How messages of the interface are written, ordered with backend lines and limited to the main window.

use super::*;

#[tokio::test]
async fn a_ui_message_is_written_only_for_the_vault_that_is_open() {
    let f = Fixture::new().await;
    f.start().await;
    let token = status().session_id.unwrap();

    ui_message(&token, UiLevel::Error, "Error: probe");
    ui_message("stale", UiLevel::Error, "from an earlier vault");
    SINK.flush_sync();

    let text = std::fs::read_to_string(f.folder().join("haex.log")).unwrap();
    assert!(text.contains("[ERROR][ui] Error: probe"));
    assert!(!text.contains("earlier vault"));
}

#[tokio::test]
async fn a_message_queued_for_the_first_vault_does_not_reach_the_second() {
    let f = Fixture::new().await;
    f.start().await;
    let first = status().session_id.unwrap();
    end();
    f.start().await;
    let second = status().session_id.unwrap();
    assert_ne!(first, second, "every unlock has its own token");

    // The webview had queued this message before the first vault closed; it arrives now.
    ui_message(&first, UiLevel::Error, "queued for the first vault");
    ui_message(&second, UiLevel::Error, "for the second vault");
    SINK.flush_sync();

    let text = std::fs::read_to_string(f.folder().join("haex.log")).unwrap();
    assert!(text.contains("for the second vault"));
    assert!(!text.contains("first vault"));
}

#[tokio::test]
async fn lines_of_the_backend_and_of_the_interface_read_in_the_order_they_came() {
    let f = Fixture::new().await;
    f.start().await;
    let token = status().session_id.unwrap();

    for n in 0..20 {
        SINK.write_record(Level::Warn, "haex::sync", &format!("backend {n}"));
        ui_message(&token, UiLevel::Warn, &format!("interface {n}"));
    }
    SINK.flush_sync();

    let text = std::fs::read_to_string(f.folder().join("haex.log")).unwrap();
    let seen: Vec<(&str, usize)> = text
        .lines()
        .filter_map(|line| {
            if line.contains("[ui]") {
                Some(("ui", line.rsplit_once("interface ")?.1.parse().ok()?))
            } else {
                Some(("backend", line.rsplit_once("backend ")?.1.parse().ok()?))
            }
        })
        .collect();
    let expected: Vec<(&str, usize)> = (0..20).flat_map(|n| [("backend", n), ("ui", n)]).collect();
    assert_eq!(seen, expected, "one story, in one order: {text}");
}

/// FR-007 and spec 098 T028: the command of the interface's messages is for the app's own window.
/// Extension frames have no IPC of their own (the capabilities name the window `main` only), and
/// no agent action, MCP tool or host method of an extension may name the command, so none of them
/// can write a line into the log.
#[test]
fn only_the_main_window_can_write_a_ui_message() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut capabilities = Vec::new();
    sources_below(&root.join("capabilities"), ".json", &mut capabilities);
    assert!(!capabilities.is_empty(), "the capabilities were found");
    for path in capabilities {
        let file = path.display();
        let text = std::fs::read_to_string(&path).unwrap();
        let capability: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            capability["windows"],
            serde_json::json!(["main"]),
            "{file} grants its permissions to the main window only"
        );
        assert!(
            capability.get("remote").is_none(),
            "{file} gives no remote origin IPC access"
        );
    }

    let mut files = Vec::new();
    for dir in [
        "src/mcp_server",
        "src/extensions/bridge",
        "src/extensions/agent_tools",
    ] {
        sources_below(&root.join(dir), ".rs", &mut files);
    }
    sources_below(&root.join("../src/lib/actions"), ".ts", &mut files);
    if let Ok(entries) = std::fs::read_dir(root.join("../src/stores")) {
        files.extend(entries.flatten().map(|e| e.path()).filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("ActionHandlers.ts"))
        }));
    }
    assert!(
        files.len() > 10,
        "the registries were found: {}",
        files.len()
    );
    let hits: Vec<String> = files
        .iter()
        .filter(|file| {
            std::fs::read_to_string(file)
                .unwrap_or_default()
                .contains("diagnostic_log_ui_message")
        })
        .map(|file| file.display().to_string())
        .collect();
    assert!(
        hits.is_empty(),
        "agents and extensions must not reach diagnostic_log_ui_message, found at {hits:?}"
    );

    // The handler list lives in the files `lib.rs` includes.
    let lib: String = ["src/lib.rs", "src/command_list.rs", "src/invoke_handler.rs"]
        .iter()
        .map(|file| std::fs::read_to_string(root.join(file)).unwrap())
        .collect();
    assert_eq!(
        lib.matches("diagnostic_log::commands::diagnostic_log_ui_message")
            .count(),
        1,
        "registered once, in the handler of the app's window"
    );
}
