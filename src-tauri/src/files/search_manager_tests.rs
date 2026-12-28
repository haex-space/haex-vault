use std::path::Path;

use tokio_util::sync::CancellationToken;

use super::*;

#[test]
fn a_cancelled_search_tells_a_waiting_window_that_it_is_incomplete() {
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sent = heard.clone();
    let channel = tauri::ipc::Channel::new(move |body| {
        sent.lock()
            .unwrap()
            .push(body.deserialize::<serde_json::Value>()?);
        Ok(())
    });

    send_end(&channel, SearchEnd::Cancelled);
    send_end(&channel, SearchEnd::of(true, true));

    assert_eq!(
        *heard.lock().unwrap(),
        [
            serde_json::json!({ "kind": "done", "truncated": false, "incomplete": true }),
            serde_json::json!({ "kind": "done", "truncated": true, "incomplete": true }),
        ]
    );
}

#[test]
fn releasing_a_drive_cancels_only_the_searches_below_it() {
    let searches = SearchManager::default();
    let token = |root: Option<&str>| {
        let cancel = CancellationToken::new();
        searches.track(root.map(PathBuf::from), cancel.clone());
        cancel
    };
    let (on_stick, below, beside, storage) = (
        token(Some("/media/u/STICK")),
        token(Some("/media/u/STICK/fotos")),
        token(Some("/media/u/STICKER")),
        token(None),
    );

    assert_eq!(searches.cancel_under(Path::new("/media/u/STICK")), 2);

    assert!(on_stick.is_cancelled() && below.is_cancelled());
    assert!(!beside.is_cancelled() && !storage.is_cancelled());
    assert_eq!(searches.running().len(), 2);
}
