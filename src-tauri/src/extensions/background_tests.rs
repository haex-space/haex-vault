//! What an extension has running without anyone looking: its list, and the event that follows
//! every change of it (spec 110 FR-030, FR-031, research R15).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{json, Value};
use uuid::Uuid;

use super::background::{Activity, ActivityKind, BACKGROUND_ACTIVITY};
use super::bridge::dispatch::Emit;
use super::host::ExtensionHost;
use super::registry::start::Started;
use crate::model_jobs::JobOwner;
use crate::passwords::clock::unix_millis;

#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Value)>>);

impl Emit for Recorder {
    fn emit(&self, event: &str, payload: Value) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((event.to_owned(), payload));
    }
}

impl Recorder {
    fn heard(&self) -> Vec<Value> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(event, _)| event == BACKGROUND_ACTIVITY)
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}

fn host() -> Arc<ExtensionHost> {
    Arc::new(ExtensionHost::default())
}

fn owner(extension_id: Uuid) -> JobOwner {
    JobOwner {
        extension_id,
        frame: "frame-1".into(),
    }
}

fn of_kind(items: &[Activity], kind: ActivityKind) -> Vec<&Activity> {
    items.iter().filter(|a| a.kind == kind).collect()
}

#[test]
fn an_extension_without_activity_lists_nothing() {
    let host = host();
    assert!(host.background_activity(Uuid::new_v4()).is_empty());
}

#[test]
fn a_model_job_is_listed_with_its_start_time_and_is_never_keepable() {
    let host = host();
    let extension = Uuid::new_v4();
    let before = unix_millis(std::time::SystemTime::now());
    let job = host
        .model_jobs()
        .start(owner(extension), Duration::from_secs(60))
        .expect("job");
    let items = host.background_activity(extension);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ActivityKind::ModelJob);
    assert_eq!(items[0].id, job.id.to_string());
    assert!(!items[0].keepable);
    assert!(items[0].started_at >= before);
    assert!(host
        .background_activity(Uuid::new_v4())
        .iter()
        .all(|a| a.id != items[0].id));

    host.model_jobs().cancel(job.id, &owner(extension));
    assert!(host.background_activity(extension).is_empty());
}

#[test]
fn a_mail_watch_is_listed_and_keepable_and_ending_it_removes_it() {
    let host = host();
    let extension = Uuid::new_v4();
    host.mail_watches.insert_for_test(extension);
    let items = host.background_activity(extension);
    let watches = of_kind(&items, ActivityKind::MailWatch);
    assert_eq!(watches.len(), 1);
    assert!(watches[0].keepable);
    assert!(watches[0].id.starts_with("test/"), "{}", watches[0].id);

    let mailbox = watches[0].id.trim_start_matches("test/").to_owned();
    assert!(host.mail_watches.stop(extension, "test", &mailbox));
    assert!(host.background_activity(extension).is_empty());
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn a_file_watch_is_keepable_unless_only_a_chooser_allowed_it() {
    let host = host();
    let extension = Uuid::new_v4();
    let quiet: Arc<dyn Emit> = Arc::new(Recorder::default());
    let ordinary = tempfile::tempdir().expect("dir");
    let chosen = tempfile::tempdir().expect("dir");
    for (rule, dir, frame) in [
        ("rule-permission", &ordinary, None),
        ("rule-choice", &chosen, Some("frame-1".to_owned())),
    ] {
        host.fs
            .watches
            .start(
                Arc::downgrade(&host),
                Arc::clone(&quiet),
                extension,
                rule.to_owned(),
                dir.path().to_path_buf(),
                frame,
            )
            .expect("watch");
    }
    let items = host.background_activity(extension);
    let watches = of_kind(&items, ActivityKind::FileWatch);
    assert_eq!(watches.len(), 2);
    let keepable = |id: &str| watches.iter().find(|a| a.id == id).map(|a| a.keepable);
    assert_eq!(keepable("rule-permission"), Some(true));
    assert_eq!(keepable("rule-choice"), Some(false));

    host.fs.watches.stop(extension, "rule-permission");
    host.fs.watches.end_frame("frame-1");
    assert!(host.background_activity(extension).is_empty());
}

#[test]
fn the_extensions_with_activity_are_all_listed_even_without_a_frame() {
    let host = host();
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    host.mail_watches.insert_for_test(first);
    let _job = host
        .model_jobs()
        .start(owner(second), Duration::from_secs(60))
        .expect("job");
    let mut expected = vec![first, second];
    expected.sort_unstable();
    assert_eq!(host.extensions_with_activity(), expected);
}

#[test]
fn every_change_of_the_set_is_emitted_with_the_extensions_backend_flag() {
    let host = host();
    let recorder = Arc::new(Recorder::default());
    host.wire_background_events(recorder.clone());
    let extension = Uuid::new_v4();

    host.mail_watches.insert_for_test(extension);
    let job = host
        .model_jobs()
        .start(owner(extension), Duration::from_secs(60))
        .expect("job");
    let heard = recorder.heard();
    assert!(heard.len() >= 2, "{heard:?}");
    let last = heard.last().expect("an event");
    assert_eq!(last["extensionId"], json!(extension.to_string()));
    assert_eq!(last["hasBackend"], json!(false));
    assert_eq!(last["items"].as_array().map(Vec::len), Some(2));
    let kinds: Vec<&str> = last["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"mailWatch") && kinds.contains(&"modelJob"));
    let mail = last["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["kind"] == "mailWatch")
        .expect("mail watch");
    assert_eq!(mail["keepable"], json!(true));
    assert!(mail["startedAt"].is_i64() || mail["startedAt"].is_u64());

    host.model_jobs().cancel(job.id, &owner(extension));
    let after = recorder.heard();
    assert_eq!(
        after.last().expect("an event")["items"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    host.mail_watches.end_all(extension);
    let ended = recorder.heard();
    assert_eq!(
        ended.last().expect("an event")["items"]
            .as_array()
            .map(Vec::len),
        Some(0),
        "the last end is told too, so a list that shows it can clear"
    );
}

#[test]
fn the_flag_says_whether_the_extensions_bundle_has_a_backend() {
    let host = host();
    let recorder = Arc::new(Recorder::default());
    host.wire_background_events(recorder.clone());
    let extension = Uuid::new_v4();
    let bundle = Uuid::new_v4();
    host.remember_started(Started {
        bundle_id: bundle,
        entry: "index.html".into(),
        csp: String::new(),
        has_backend: true,
    });
    host.note_effective(extension, bundle);
    assert!(host.has_backend(extension));

    host.mail_watches.insert_for_test(extension);
    let heard = recorder.heard();
    assert_eq!(heard.last().expect("an event")["hasBackend"], json!(true));
    assert!(!host.has_backend(Uuid::new_v4()));
}

#[test]
fn what_was_kept_without_a_frame_still_ends_when_the_vault_closes() {
    let host = host();
    let extension = Uuid::new_v4();
    // The last frame is gone, the user kept the watch: nothing but the registry knows the extension.
    host.mail_watches.insert_for_test(extension);
    assert!(host.frames.extension_ids().is_empty());
    assert!(!host.background_activity(extension).is_empty());

    host.end_all_running();

    assert!(host.background_activity(extension).is_empty());
    assert!(host.extensions_with_activity().is_empty());
}

#[test]
fn two_mail_watches_whose_names_join_to_the_same_text_keep_their_own_ids() {
    let host = host();
    let extension = Uuid::new_v4();
    host.mail_watches
        .insert_named_for_test(extension, "a/b", "c");
    host.mail_watches
        .insert_named_for_test(extension, "a", "b/c");
    let items = host.background_activity(extension);
    let ids: std::collections::HashSet<_> = items.iter().map(|item| item.id.clone()).collect();
    assert_eq!(ids.len(), 2, "{items:?}");

    let first = items
        .iter()
        .find(|item| item.id.starts_with("a%2Fb/"))
        .expect("first");
    assert!(host.mail_watches.end_item(extension, &first.id));
    let left = host.background_activity(extension);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, "a/b/c");
}
