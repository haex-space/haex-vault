use super::*;

fn progress(done: u64, total: u64) -> LinkProgress {
    LinkProgress { done, total }
}

#[test]
fn the_percent_is_the_whole_percent_below_the_share_done() {
    assert_eq!(progress(0, 200).percent(), 0);
    assert_eq!(
        progress(1, 200).percent(),
        0,
        "never rounds up to a started percent"
    );
    assert_eq!(progress(2, 200).percent(), 1);
    assert_eq!(progress(100, 200).percent(), 50);
    assert_eq!(
        progress(199, 200).percent(),
        99,
        "not 100 before everything is over"
    );
    assert_eq!(progress(200, 200).percent(), 100);
}

#[test]
fn an_empty_snapshot_counts_as_done() {
    assert_eq!(progress(0, 0).percent(), 100);
}

#[test]
fn more_than_the_total_never_shows_more_than_a_hundred() {
    assert_eq!(progress(300, 200).percent(), 100);
}

#[test]
fn huge_sizes_do_not_overflow() {
    assert_eq!(progress(u64::MAX / 2, u64::MAX).percent(), 49);
    assert_eq!(progress(u64::MAX, u64::MAX).percent(), 100);
}

#[test]
fn the_status_sent_to_the_interface_names_the_progress_in_camel_case() {
    let status = LinkingStatus {
        stage: LinkingStage::Transferring,
        new_device_name: Some("laptop".into()),
        progress: Some(progress(5, 10)),
        remote_id: Some("ab".repeat(32)),
        link_id: None,
    };
    assert_eq!(
        serde_json::to_value(status).expect("serialize"),
        serde_json::json!({
            "stage": "transferring",
            "newDeviceName": "laptop",
            "progress": { "done": 5, "total": 10 },
            "remoteId": "ab".repeat(32),
            "linkId": null,
        })
    );
}

#[test]
fn the_join_state_carries_the_progress_and_the_other_device_next_to_its_tag() {
    let state = LinkJoinState::Transferring {
        progress: progress(3, 4),
        remote_id: "cd".repeat(32),
    };
    assert_eq!(
        serde_json::to_value(state).expect("serialize"),
        serde_json::json!({
            "state": "transferring",
            "progress": { "done": 3, "total": 4 },
            "remoteId": "cd".repeat(32),
        })
    );
}

#[test]
fn the_wait_for_the_answer_names_the_other_device_too() {
    let state = LinkJoinState::WaitingForConfirmation {
        remote_id: "ef".repeat(32),
    };
    assert_eq!(
        serde_json::to_value(state).expect("serialize"),
        serde_json::json!({
            "state": "waiting_for_confirmation",
            "remoteId": "ef".repeat(32),
        })
    );
}

#[test]
fn a_paused_join_carries_where_it_stopped_and_whether_it_is_trying_again() {
    let state = LinkJoinState::Paused {
        progress: progress(3, 4),
        reconnecting: true,
        remote_id: "ab".repeat(32),
    };
    assert_eq!(
        serde_json::to_value(state).expect("serialize"),
        serde_json::json!({
            "state": "paused",
            "progress": { "done": 3, "total": 4 },
            "reconnecting": true,
            "remoteId": "ab".repeat(32),
        })
    );
}

#[test]
fn a_link_that_cannot_continue_names_its_reason() {
    assert_eq!(
        serde_json::to_value(LinkJoinState::Failed {
            reason: LinkFailure::CannotContinue
        })
        .expect("serialize"),
        serde_json::json!({ "state": "failed", "reason": "cannot_continue" })
    );
}
