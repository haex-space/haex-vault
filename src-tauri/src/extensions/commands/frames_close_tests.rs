//! What closing a frame ends and what the user's answer keeps (spec 110 FR-029 to FR-032,
//! research R15): `keep` leaves the keepable activity of the last frame of an extension with a
//! backend running; a job and a chooser-authorized watch always end with their frame.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use super::{close_frame, reload_frame};
use crate::extensions::background::{Activity, ActivityKind};
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::host::ExtensionHost;
use crate::extensions::registry::start::Started;
use crate::model_jobs::JobOwner;

struct Silent;

impl Emit for Silent {
    fn emit(&self, _event: &str, _payload: Value) {}
}

/// An extension with a backend (or without), `frames` open frames, and one of each keepable thing
/// a frame or a backend may have started, without a real shell or lobby.
struct Scene {
    host: Arc<ExtensionHost>,
    extension: Uuid,
    frames: Vec<String>,
    // Keeps the watched folders alive.
    _dirs: Vec<tempfile::TempDir>,
}

fn scene(has_backend: bool, frames: usize) -> Scene {
    let host = Arc::new(ExtensionHost::default());
    let extension = Uuid::new_v4();
    let bundle = Uuid::new_v4();
    host.remember_started(Started {
        bundle_id: bundle,
        entry: "index.html".into(),
        csp: String::new(),
        has_backend,
    });
    host.note_effective(extension, bundle);
    let frames: Vec<String> = (0..frames)
        .map(|n| {
            host.frames
                .open(extension, bundle, &format!("tab-{n}"))
                .frame
                .clone()
        })
        .collect();
    let first = frames[0].clone();
    let mut dirs = Vec::new();
    let quiet: Arc<dyn Emit> = Arc::new(Silent);
    for (rule, frame) in [("by-permission", None), ("by-choice", Some(first.clone()))] {
        let dir = tempfile::tempdir().expect("dir");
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
        dirs.push(dir);
    }
    host.mail_watches.insert_for_test(extension);
    host.model_jobs()
        .start(
            JobOwner {
                extension_id: extension,
                frame: first,
            },
            Duration::from_secs(60),
        )
        .expect("job");
    Scene {
        host,
        extension,
        frames,
        _dirs: dirs,
    }
}

impl Scene {
    fn left(&self) -> Vec<Activity> {
        self.host.background_activity(self.extension)
    }

    fn kinds(&self) -> Vec<ActivityKind> {
        let mut kinds: Vec<ActivityKind> = self.left().iter().map(|a| a.kind).collect();
        kinds.sort_unstable();
        kinds
    }
}

#[test]
fn closing_without_keep_ends_everything_as_before() {
    let s = scene(true, 1);
    assert_eq!(s.left().len(), 4);
    close_frame(&s.host, &Silent, &s.frames[0], false);
    assert!(s.left().is_empty(), "{:?}", s.left());
}

#[test]
fn keep_on_the_last_frame_of_a_backend_extension_leaves_what_the_user_may_keep() {
    let s = scene(true, 1);
    close_frame(&s.host, &Silent, &s.frames[0], true);
    // The watch a chooser allowed and the job end with their frame; the others stay.
    assert_eq!(
        s.kinds(),
        vec![ActivityKind::FileWatch, ActivityKind::MailWatch]
    );
    let watch = s
        .left()
        .into_iter()
        .find(|a| a.kind == ActivityKind::FileWatch)
        .expect("the watch");
    assert_eq!(watch.id, "by-permission");
    assert!(watch.keepable);
}

#[test]
fn keep_while_another_frame_is_open_ends_only_what_belongs_to_the_closed_frame() {
    let s = scene(true, 2);
    close_frame(&s.host, &Silent, &s.frames[0], true);
    assert_eq!(
        s.kinds(),
        vec![ActivityKind::FileWatch, ActivityKind::MailWatch]
    );
    // Without the keep, the other frame still holds the extension open: nothing more ends.
    let t = scene(true, 2);
    close_frame(&t.host, &Silent, &t.frames[0], false);
    assert_eq!(
        t.kinds(),
        vec![ActivityKind::FileWatch, ActivityKind::MailWatch]
    );
}

#[test]
fn an_extension_without_a_backend_ignores_keep() {
    let s = scene(false, 1);
    close_frame(&s.host, &Silent, &s.frames[0], true);
    assert!(s.left().is_empty(), "{:?}", s.left());
}

#[test]
fn a_chooser_authorized_watch_and_a_job_end_with_their_frame_whatever_the_answer() {
    for keep in [false, true] {
        let s = scene(true, 1);
        close_frame(&s.host, &Silent, &s.frames[0], keep);
        let left = s.left();
        assert!(
            left.iter()
                .all(|a| a.kind != ActivityKind::ModelJob && a.id != "by-choice"),
            "keep={keep}: {left:?}"
        );
    }
}

#[test]
fn a_reload_asks_nothing_and_ends_nothing_the_user_may_keep() {
    let s = scene(true, 1);
    reload_frame(&s.host, &s.frames[0]);
    let kinds = s.kinds();
    assert!(kinds.contains(&ActivityKind::MailWatch));
    assert!(kinds.contains(&ActivityKind::FileWatch));
    // The watch of the page's chooser and the job end with the old page's choices only on close.
    assert!(s.left().iter().any(|a| a.id == "by-permission"));
}

#[test]
fn closing_an_unknown_frame_changes_nothing() {
    let s = scene(true, 1);
    close_frame(&s.host, &Silent, "no-such-frame", true);
    assert_eq!(s.left().len(), 4);
}
