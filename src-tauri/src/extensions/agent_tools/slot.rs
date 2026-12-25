//! The tool connection of one frame session (spec 018, research R10, R11): opened on the first
//! call, closed with the session, and replaced after the frame loads a new page. The session also
//! counts the tool calls in flight, so a host prompt the extension raises meanwhile can name the
//! agent as its cause.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::channel::mpsc::{unbounded, UnboundedSender};
use rmcp::service::{Peer, RoleClient};
use serde_json::Value;

use super::link::{connect, Link};
use crate::locks::lock_or_recover;

/// An open connection and the tools the extension reported in `tools/list`.
pub struct McpLink {
    link: Link,
    tools: Vec<String>,
}

impl McpLink {
    pub fn peer(&self) -> &Peer<RoleClient> {
        self.link.peer()
    }

    /// The names from `tools/list`, in the extension's order.
    pub fn tools(&self) -> &[String] {
        &self.tools
    }

    fn cancel(&self) {
        self.link.cancellation_token().cancel();
    }
}

/// Why no connection could be opened.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("the frame session is closed")]
    Closed,
    #[error("the extension did not complete the MCP handshake: {0}")]
    Handshake(String),
    #[error("the extension did not list its tools: {0}")]
    List(String),
}

/// The connection slot of a frame session.
#[derive(Default)]
pub struct McpSlot {
    /// Where the extension's messages go while a connection is open or opening.
    inbound: Mutex<Option<UnboundedSender<Value>>>,
    current: Mutex<Option<Arc<McpLink>>>,
    /// Only one caller opens a connection; the others wait for it and reuse it.
    opening: tokio::sync::Mutex<()>,
    /// Serializes the commit of a newly opened connection with reset/close. Without this,
    /// a reload racing an in-progress handshake could put the old page's link back into `current`.
    state: Mutex<()>,
    generation: AtomicU64,
    closed: AtomicBool,
    in_flight: AtomicUsize,
}

impl McpSlot {
    /// A message of the extension (`extension_mcp_send`); dropped while no connection is open.
    pub fn deliver(&self, message: Value) {
        match lock_or_recover(&self.inbound).as_ref() {
            Some(inbound) => {
                let _ = inbound.unbounded_send(message);
            }
            None => log::warn!(
                "agent tools: dropped {} for a frame without a connection",
                super::commands::summary(&message)
            ),
        }
    }

    /// The open connection, or a new one: handshake and `tools/list`, with `send` carrying
    /// haex-vault's messages to the frame. No time limit of its own; the caller bounds it (R9).
    pub async fn link<F>(&self, send: F) -> Result<Arc<McpLink>, LinkError>
    where
        F: Fn(Value) + Send + 'static,
    {
        let _opening = self.opening.lock().await;
        let (inbound, receive) = unbounded();
        let generation = {
            let _state = lock_or_recover(&self.state);
            if self.closed.load(Ordering::SeqCst) {
                return Err(LinkError::Closed);
            }
            if let Some(link) = lock_or_recover(&self.current).clone() {
                if !link.link.is_closed() {
                    return Ok(link);
                }
            }
            *lock_or_recover(&self.inbound) = Some(inbound);
            self.generation.load(Ordering::SeqCst)
        };
        let opened = async {
            let link = connect(send, receive)
                .await
                .map_err(|error| LinkError::Handshake(error.to_string()))?;
            let tools = link
                .peer()
                .list_all_tools()
                .await
                .map_err(|error| LinkError::List(error.to_string()))?;
            Ok(Arc::new(McpLink {
                link,
                tools: tools.iter().map(|tool| tool.name.to_string()).collect(),
            }))
        }
        .await;
        let link = match opened {
            Ok(link) => link,
            Err(error) => {
                lock_or_recover(&self.inbound).take();
                return Err(error);
            }
        };
        let _state = lock_or_recover(&self.state);
        if self.closed.load(Ordering::SeqCst)
            || self.generation.load(Ordering::SeqCst) != generation
        {
            link.cancel();
            return Err(LinkError::Closed);
        }
        *lock_or_recover(&self.current) = Some(Arc::clone(&link));
        Ok(link)
    }

    /// Ends the connection; calls waiting for the extension fail. The next call opens a new one,
    /// as after the frame loaded a new page.
    pub fn reset(&self) {
        let _state = lock_or_recover(&self.state);
        self.generation.fetch_add(1, Ordering::SeqCst);
        lock_or_recover(&self.inbound).take();
        if let Some(link) = lock_or_recover(&self.current).take() {
            link.cancel();
        }
    }

    /// Ends the connection for good: the session is closed.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.reset();
    }

    /// Counts a tool call until the returned guard is dropped.
    pub fn begin_call(&self) -> CallGuard<'_> {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        CallGuard(&self.in_flight)
    }

    pub fn calls_in_flight(&self) -> usize {
        self.in_flight.load(Ordering::SeqCst)
    }
}

impl std::fmt::Debug for McpSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpSlot")
            .field("open", &lock_or_recover(&self.current).is_some())
            .field("closed", &self.closed.load(Ordering::SeqCst))
            .field("in_flight", &self.calls_in_flight())
            .finish()
    }
}

/// One tool call in flight; see [`McpSlot::begin_call`].
pub struct CallGuard<'a>(&'a AtomicUsize);

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
