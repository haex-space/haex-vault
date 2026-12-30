//! Frame sessions (research R13, R14): haex-vault's own window opens a session for every extension
//! frame it mounts. The session, never the extension, says which extension a bridge call comes
//! from. Sessions live in memory and end with the frame or the process (ADR-0003: one process, one
//! vault).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use url::Url;
use uuid::Uuid;

use super::header_icons::HeaderChannel;
use crate::extensions::agent_tools::slot::McpSlot;
use crate::extensions::protocol::token;
use crate::locks::lock_or_recover;

/// What a frame shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    /// A stored bundle, served by haex-vault's protocol.
    Bundle(Uuid),
    /// A development server on this device (US12); haex-vault serves nothing for it.
    DevServer,
}

impl FrameSource {
    /// The bundle of a frame that runs one.
    pub fn bundle(self) -> Option<Uuid> {
        match self {
            Self::Bundle(id) => Some(id),
            Self::DevServer => None,
        }
    }
}

#[derive(Debug)]
pub struct FrameSession {
    /// Serializes teardown with permission-prompt registration and emission.
    lifecycle: Mutex<()>,
    ended: AtomicBool,
    /// Counts the page loads in this frame: what a replaced page asked for is not shown.
    page: AtomicU64,
    /// Random id the frontend uses for bridge calls; the extension never sees it.
    pub frame: String,
    pub extension_id: Uuid,
    pub source: FrameSource,
    pub dev_origin: Option<String>,
    pub tab_id: String,
    /// Start token in the frame URL; HTML of the extension is served only with it.
    pub token: String,
    pub opened_at: Instant,
    /// The agent's tool connection to this frame (spec 018).
    pub mcp: McpSlot,
    /// What the frame's header remembers (spec 090).
    pub header: HeaderChannel,
}

impl FrameSession {
    /// Runs work that may register or emit a frame-scoped request only while this frame is live.
    pub(crate) fn while_open<R>(&self, action: impl FnOnce() -> R) -> Option<R> {
        let _lifecycle = lock_or_recover(&self.lifecycle);
        if self.ended.load(Ordering::Acquire) {
            None
        } else {
            Some(action())
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.ended.load(Ordering::Acquire)
    }

    /// The page that is loaded now.
    pub(crate) fn page(&self) -> u64 {
        self.page.load(Ordering::Acquire)
    }

    /// Whether the frame is live and still shows `page`.
    pub(crate) fn still_shows(&self, page: u64) -> bool {
        self.is_open() && self.page() == page
    }

    pub(crate) fn next_page(&self) {
        self.page.fetch_add(1, Ordering::AcqRel);
    }

    fn end(&self) {
        let _lifecycle = lock_or_recover(&self.lifecycle);
        self.ended.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct FrameRegistry {
    sessions: Mutex<HashMap<String, Arc<FrameSession>>>,
}

impl FrameRegistry {
    fn sessions(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<FrameSession>>> {
        lock_or_recover(&self.sessions)
    }

    /// Opens the session of a frame that runs the stored bundle `bundle_id`.
    pub fn open(&self, extension_id: Uuid, bundle_id: Uuid, tab_id: &str) -> Arc<FrameSession> {
        self.open_with(extension_id, FrameSource::Bundle(bundle_id), tab_id, None)
    }

    /// Opens the session of a frame that shows a development server.
    pub fn open_dev(
        &self,
        extension_id: Uuid,
        tab_id: &str,
        dev_origin: Option<String>,
    ) -> Arc<FrameSession> {
        self.open_with(extension_id, FrameSource::DevServer, tab_id, dev_origin)
    }

    fn open_with(
        &self,
        extension_id: Uuid,
        source: FrameSource,
        tab_id: &str,
        dev_origin: Option<String>,
    ) -> Arc<FrameSession> {
        let session = Arc::new(FrameSession {
            lifecycle: Mutex::new(()),
            ended: AtomicBool::new(false),
            page: AtomicU64::new(0),
            frame: token::mint(),
            extension_id,
            source,
            dev_origin,
            tab_id: tab_id.to_owned(),
            token: token::mint(),
            opened_at: Instant::now(),
            mcp: McpSlot::default(),
            header: HeaderChannel::default(),
        });
        self.sessions()
            .insert(session.frame.clone(), Arc::clone(&session));
        session
    }

    /// The extensions that have a frame open.
    pub fn extension_ids(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self
            .sessions()
            .values()
            .map(|session| session.extension_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Ends a session and its tool connection.
    pub fn close(&self, frame: &str) -> Option<Arc<FrameSession>> {
        let mut sessions = self.sessions();
        let session = sessions.remove(frame)?;
        drop(sessions);
        // `end` waits for any in-flight frame-scoped action. Do not hold the registry lock while
        // it waits, or closing one frame can block bridge lookups for every other frame.
        session.end();
        session.mcp.close();
        Some(session)
    }

    pub fn allows_dev_navigation(&self, target: &Url) -> bool {
        if target.scheme() != "http"
            || !matches!(target.host_str(), Some("localhost" | "127.0.0.1"))
            || !target.username().is_empty()
            || target.password().is_some()
        {
            return false;
        }
        let origin = target.origin().ascii_serialization();
        self.sessions().values().any(|session| {
            session.source == FrameSource::DevServer
                && session.dev_origin.as_deref() == Some(origin.as_str())
        })
    }

    pub fn get(&self, frame: &str) -> Option<Arc<FrameSession>> {
        self.sessions().get(frame).cloned()
    }

    /// The session of `extension_id` whose start token is `given`.
    pub fn by_token(&self, extension_id: Uuid, given: &str) -> Option<Arc<FrameSession>> {
        self.sessions()
            .values()
            .find(|s| s.extension_id == extension_id && token::matches(&s.token, given))
            .cloned()
    }

    /// The extensions with at least one open frame.
    pub fn extensions(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self.sessions().values().map(|s| s.extension_id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Every open frame of an extension, newest first.
    pub fn of_extension(&self, extension_id: Uuid) -> Vec<Arc<FrameSession>> {
        let mut frames: Vec<_> = self
            .sessions()
            .values()
            .filter(|s| s.extension_id == extension_id)
            .cloned()
            .collect();
        frames.sort_by_key(|s| std::cmp::Reverse(s.opened_at));
        frames
    }
}

#[cfg(test)]
#[path = "frames_tests.rs"]
mod tests;
