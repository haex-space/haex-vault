//! What only the tests need of `watch`: helpers that are no part of the app.

use super::*;

pub const MIN_INTERVAL: Duration = Duration::from_millis(200);

impl MailWatches {
    /// Registers a watch of `extension_id` that runs nothing, for tests of when watches end.
    pub fn insert_for_test(&self, extension_id: Uuid) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(
            (extension_id, "test".into(), format!("box-{id}")),
            Watch {
                id,
                stop: CancellationToken::new(),
                host: "imap.example.org".into(),
                port: 993,
                started_at: unix_millis(SystemTime::now()),
            },
        );
        self.changed.notify(extension_id);
    }
}
