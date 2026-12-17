//! The TCP ports this process listens on (spec 123 FR-015, research R12). Every listener the
//! host opens is bound through [`bind_tcp`] (or [`bind_std`]); the ports are kept in one
//! process-wide set so the `web` permission can refuse a request to the host's own services (the
//! browser bridge, the MCP server, the media server): a loopback grant must never turn into a
//! way to talk to the host's own doors.
//!
//! A port stays in the set while its listener lives, so the answer is current without any
//! bookkeeping at the call sites. A CI check (`scripts/check-host-listeners.ts`) keeps every
//! other module from binding a listener directly.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::{Mutex, PoisonError};

/// Port → number of live listeners on it. One port can have several (IPv4 and IPv6 loopback of
/// the browser bridge), which end independently.
static PORTS: Mutex<Option<HashMap<u16, usize>>> = Mutex::new(None);

fn ports() -> std::sync::MutexGuard<'static, Option<HashMap<u16, usize>>> {
    PORTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the host itself listens on `port` (on any address: only the port is compared, so
/// `127.0.0.1`, `[::1]`, `localhost` and every other spelling of this device are caught alike).
pub fn is_own_port(port: u16) -> bool {
    ports().as_ref().is_some_and(|map| map.contains_key(&port))
}

/// Keeps one port in the set until it is dropped.
#[derive(Debug)]
pub struct ListenerGuard {
    port: u16,
}

impl ListenerGuard {
    fn new(port: u16) -> Self {
        *ports()
            .get_or_insert_with(HashMap::new)
            .entry(port)
            .or_insert(0) += 1;
        Self { port }
    }
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let mut guard = ports();
        let Some(map) = guard.as_mut() else { return };
        if let Some(count) = map.get_mut(&self.port) {
            *count -= 1;
            if *count == 0 {
                map.remove(&self.port);
            }
        }
    }
}

/// A listener together with its entry in the set: the port leaves the set when the listener is
/// dropped. Used like the listener itself.
#[derive(Debug)]
pub struct Owned<L> {
    listener: L,
    _guard: ListenerGuard,
}

impl<L> Deref for Owned<L> {
    type Target = L;

    fn deref(&self) -> &L {
        &self.listener
    }
}

/// An own tokio listener.
pub type OwnListener = Owned<tokio::net::TcpListener>;
/// An own blocking listener.
pub type OwnStdListener = Owned<std::net::TcpListener>;

/// Binds a tokio listener and records its port (the one the OS chose for port 0).
pub async fn bind_tcp<A: tokio::net::ToSocketAddrs>(address: A) -> io::Result<OwnListener> {
    let listener = tokio::net::TcpListener::bind(address).await?;
    let port = listener.local_addr().map(|a: SocketAddr| a.port())?;
    Ok(Owned {
        listener,
        _guard: ListenerGuard::new(port),
    })
}

/// Binds a blocking listener and records its port.
pub fn bind_std<A: std::net::ToSocketAddrs>(address: A) -> io::Result<OwnStdListener> {
    let listener = std::net::TcpListener::bind(address)?;
    let port = listener.local_addr().map(|a: SocketAddr| a.port())?;
    Ok(Owned {
        listener,
        _guard: ListenerGuard::new(port),
    })
}

#[cfg(test)]
#[path = "host_listeners_tests.rs"]
mod tests;
