//! What only the tests need of `connect_claude`: helpers that are no part of the app.

use super::*;

impl ClaudeConnectSession {
    /// Replaces the writer of a test double, to see what is written to the program and when.
    pub(crate) fn set_writer_for_test(&mut self, writer: Box<dyn Write + Send>) {
        self.writer = writer;
    }

    /// Builds a session around an injected event channel instead of a real
    /// PTY/`claude` process, so `providers::connect`'s auto-completion
    /// watcher can be tested by feeding it `ReaderEvent`s directly. The
    /// child is a real, disposable platform-compatible process
    /// (`portable_pty::Child` is already implemented for
    /// `std::process::Child`) purely so `Drop` has something harmless to
    /// kill; nothing reads or writes through it.
    pub(crate) fn new_for_test(
        events: mpsc::UnboundedReceiver<ReaderEvent>,
        token_ready: Arc<Notify>,
    ) -> Self {
        Self::new_for_test_with(events, token_ready, None)
    }

    /// [`Self::new_for_test`] around the given runtime, for a test that looks at what the flow
    /// does to the version it ran (spec 094 FR-022).
    pub(crate) fn new_for_test_with(
        events: mpsc::UnboundedReceiver<ReaderEvent>,
        token_ready: Arc<Notify>,
        runtime: Option<DelegateRuntime>,
    ) -> Self {
        #[cfg(windows)]
        let child = std::process::Command::new("timeout")
            .args(["/T", "300", "/NOBREAK"])
            .spawn()
            .expect("spawn a disposable placeholder child for the test double");
        #[cfg(not(windows))]
        let child = std::process::Command::new("sleep")
            .arg("300")
            .spawn()
            .expect("spawn a disposable placeholder child for the test double");
        let scratch = tempfile::TempDir::new().expect("allocate a temp dir for the test double");
        Self {
            id: Uuid::new_v4(),
            child: Box::new(child),
            _registration: None,
            writer: Box::new(std::io::sink()),
            events,
            token_ready,
            _run: RunFolder::create(scratch.path(), scratch.path())
                .expect("allocate a run folder for the test double"),
            runtime: runtime.unwrap_or_else(|| {
                DelegateRuntime::for_stub("claude", scratch.path().join("claude"), scratch.path())
            }),
        }
    }
}
