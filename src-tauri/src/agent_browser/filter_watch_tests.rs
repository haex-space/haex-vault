use serde_json::json;

use crate::agent_browser::filter_watch::page_target;

#[test]
fn a_page_target_is_named_by_its_id() {
    let attached = json!({ "targetInfo": { "type": "page", "targetId": "ABC" }, "sessionId": "S" });
    assert_eq!(page_target(&attached), Some("ABC"));
}

#[test]
fn a_worker_or_a_frame_in_its_own_process_is_no_page() {
    for kind in [
        "service_worker",
        "shared_worker",
        "iframe",
        "browser",
        "other",
    ] {
        let attached = json!({ "targetInfo": { "type": kind, "targetId": "ABC" } });
        assert_eq!(page_target(&attached), None, "{kind}");
    }
}

#[test]
fn a_page_without_an_id_is_ignored() {
    let attached = json!({ "targetInfo": { "type": "page" } });
    assert_eq!(page_target(&attached), None);
}
