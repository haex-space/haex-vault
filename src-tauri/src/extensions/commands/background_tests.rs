//! The vault-wide list of what extensions have running, and ending it (spec 110 FR-031, research
//! R15): `extension_background_activity_list` and `extension_background_activity_end`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use super::{end, list};
use crate::error::HaexError;
use crate::extensions::background::ActivityKind;
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::host::ExtensionHost;
use crate::model_jobs::bridge::COMPLETED_EVENT;
use crate::model_jobs::JobOwner;

struct Silent;

impl Emit for Silent {
    fn emit(&self, _event: &str, _payload: Value) {}
}

fn names(extension: Uuid) -> String {
    format!("Extension {}", &extension.to_string()[..4])
}

fn watching(host: &Arc<ExtensionHost>, extension: Uuid, rule: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("dir");
    let quiet: Arc<dyn Emit> = Arc::new(Silent);
    host.fs
        .watches
        .start(
            Arc::downgrade(host),
            quiet,
            extension,
            rule.to_owned(),
            dir.path().to_path_buf(),
            None,
        )
        .expect("watch");
    dir
}

#[test]
fn the_list_holds_the_items_of_all_extensions_with_the_extensions_name() {
    let host = Arc::new(ExtensionHost::default());
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    let _a = watching(&host, first, "rule");
    host.mail_watches.insert_for_test(second);
    let listed = list(&host, names);
    assert_eq!(listed.len(), 2);
    let of_first = listed
        .iter()
        .find(|e| e.extension_id == first.to_string())
        .expect("the first extension's item");
    assert_eq!(of_first.extension_name, names(first));
    assert!(!of_first.has_backend, "no started bundle, so no backend");
    assert_eq!(of_first.kind, ActivityKind::FileWatch);
    assert_eq!(of_first.id, "rule");
    assert!(of_first.keepable);
    assert!(listed
        .iter()
        .any(|e| e.extension_id == second.to_string() && e.kind == ActivityKind::MailWatch));
}

#[test]
fn an_idle_vault_lists_nothing() {
    assert!(list(&ExtensionHost::default(), names).is_empty());
}

#[test]
fn ending_one_item_leaves_the_others() {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();
    let _a = watching(&host, extension, "one");
    let _b = watching(&host, extension, "two");
    end(
        &host,
        &Silent,
        &extension.to_string(),
        Some(ActivityKind::FileWatch),
        Some("one"),
    )
    .expect("end");
    let left = host.background_activity(extension);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, "two");
}

#[test]
fn ending_a_kind_ends_all_of_it_and_nothing_else() {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();
    let _a = watching(&host, extension, "one");
    let _b = watching(&host, extension, "two");
    host.mail_watches.insert_for_test(extension);
    end(
        &host,
        &Silent,
        &extension.to_string(),
        Some(ActivityKind::FileWatch),
        None,
    )
    .expect("end");
    let left = host.background_activity(extension);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].kind, ActivityKind::MailWatch);
}

#[test]
fn ending_an_extension_ends_all_of_it_and_not_another_extensions() {
    let host = Arc::new(ExtensionHost::default());
    let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
    let _a = watching(&host, mine, "one");
    host.mail_watches.insert_for_test(mine);
    let job = host
        .model_jobs()
        .start(
            JobOwner {
                extension_id: mine,
                frame: "frame".into(),
            },
            Duration::from_secs(60),
        )
        .expect("job");
    host.mail_watches.insert_for_test(other);
    end(&host, &Silent, &mine.to_string(), None, None).expect("end");
    assert!(host.background_activity(mine).is_empty());
    assert!(host.model_jobs().get(job.id).is_none());
    assert_eq!(host.background_activity(other).len(), 1);
}

#[test]
fn ending_twice_is_no_error() {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();
    let _a = watching(&host, extension, "one");
    for _ in 0..2 {
        end(&host, &Silent, &extension.to_string(), None, Some("one")).expect("end");
    }
    assert!(host.background_activity(extension).is_empty());
}

#[test]
fn an_item_of_another_extension_is_not_ended_by_naming_its_id() {
    let host = Arc::new(ExtensionHost::default());
    let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
    let _a = watching(&host, other, "shared-name");
    end(&host, &Silent, &mine.to_string(), None, Some("shared-name")).expect("end");
    assert_eq!(host.background_activity(other).len(), 1);
}

#[test]
fn an_id_that_is_no_extension_id_is_refused_with_the_usual_error() {
    let host = ExtensionHost::default();
    assert!(matches!(
        end(&host, &Silent, "not-a-uuid", None, None),
        Err(HaexError::ExtensionNotFound)
    ));
}

#[derive(Default)]
struct Heard(Mutex<Vec<Value>>);

impl Emit for Heard {
    fn emit(&self, _event: &str, payload: Value) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(payload);
    }
}

#[test]
fn ending_a_model_job_tells_the_open_frame_it_was_cancelled() {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();
    let frame = host
        .frames
        .open(extension, Uuid::new_v4(), "tab")
        .frame
        .clone();
    let job = host
        .model_jobs()
        .start(
            JobOwner {
                extension_id: extension,
                frame: frame.clone(),
            },
            Duration::from_secs(60),
        )
        .expect("job");
    let heard = Heard::default();
    end(
        &host,
        &heard,
        &extension.to_string(),
        Some(ActivityKind::ModelJob),
        None,
    )
    .expect("end");
    let heard = heard.0.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0]["frame"], frame);
    assert_eq!(heard[0]["type"], COMPLETED_EVENT);
    assert_eq!(heard[0]["data"]["jobId"], job.id.to_string());
    assert_eq!(heard[0]["data"]["status"], "cancelled");
}
