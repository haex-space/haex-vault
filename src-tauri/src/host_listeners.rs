//! The TCP ports this process listens on (spec 123 FR-015, research R12). Every listener the
//! host opens is bound through [`bind_tcp`] (or [`bind_std`]); the ports are kept in one
//! process-wide set so the `web` permission (`is_own`) can refuse a request to the host's own services (the
//! browser bridge, the MCP server, the media server): a loopback grant must never turn into a
//! way to talk to the host's own doors.
//!
//! A port stays in the set while its listener lives, so the answer is current without any
//! bookkeeping at the call sites. A CI check (`scripts/check-host-listeners.ts`) keeps every
//! other module from binding a listener directly.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::ops::Deref;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::net_class::AddressClass;

/// What the live listeners of one port are: how many, and how many of them are not bound to a
/// loopback address (an unspecified bind such as `0.0.0.0` counts: the network reaches it).
#[derive(Debug, Default, Clone, Copy)]
struct PortEntry {
    listeners: usize,
    reachable_from_network: usize,
}

/// Port to its live listeners. One port can have several (IPv4 and IPv6 loopback of the browser
/// bridge), which end independently.
static PORTS: Mutex<Option<HashMap<u16, PortEntry>>> = Mutex::new(None);

fn ports() -> std::sync::MutexGuard<'static, Option<HashMap<u16, PortEntry>>> {
    PORTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the host itself listens where an address of `class` with `port` would reach it
/// (FR-015). A loopback-class address matches every port with a listener, whichever loopback
/// address it was bound to (`127.0.0.2:P` and `[::1]:P` reach a listener on `127.0.0.1:P`'s
/// port too, and a wildcard bind). A local-network address matches only a port with a listener
/// that was not bound loopback-only, so a device in the network that merely uses the same port
/// number is not refused. A public address never matches.
pub fn is_own(class: AddressClass, port: u16) -> bool {
    let guard = ports();
    let Some(entry) = guard.as_ref().and_then(|map| map.get(&port)) else {
        return false;
    };
    match class {
        AddressClass::Loopback => true,
        AddressClass::LocalNetwork => entry.reachable_from_network > 0,
        AddressClass::Public => false,
    }
}

/// The addresses of this device's interfaces are read again after this long.
const INTERFACES_FRESH: Duration = Duration::from_secs(10);

/// The addresses of this device's interfaces, canonical (`::ffff:a.b.c.d` as IPv4) and read at
/// most every [`INTERFACES_FRESH`].
static INTERFACES: Mutex<Option<(Instant, Vec<IpAddr>)>> = Mutex::new(None);

/// Whether `ip` is an address of one of this device's own interfaces.
pub fn is_own_interface_address(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    let mut guard = INTERFACES.lock().unwrap_or_else(PoisonError::into_inner);
    let stale = guard
        .as_ref()
        .is_none_or(|(read, _)| read.elapsed() >= INTERFACES_FRESH);
    if stale {
        let addresses = netdev::get_interfaces()
            .iter()
            .flat_map(netdev::Interface::ip_addrs)
            .map(|address| address.to_canonical())
            .collect();
        *guard = Some((Instant::now(), addresses));
    }
    guard
        .as_ref()
        .is_some_and(|(_, addresses)| addresses.contains(&ip))
}

/// Whether a connection to `ip:port` reaches a listener of the host (FR-015). Like [`is_own`]
/// for the address's class, with one more case: an address of one of this device's own
/// interfaces reaches every listener that is not bound loopback-only, also when the address
/// itself is public (a global IPv6 address of the device, a public IPv4 address on the
/// interface) and so has no class that says so.
pub fn reaches_own_listener(ip: IpAddr, port: u16) -> bool {
    reaches_own_listener_with(ip, port, is_own_interface_address)
}

fn reaches_own_listener_with(ip: IpAddr, port: u16, own_address: impl Fn(IpAddr) -> bool) -> bool {
    let class = AddressClass::of_ip(ip);
    if is_own(class, port) {
        return true;
    }
    // Only a public address can still be a device's own; ask the interfaces only then, and only
    // for a port someone listens on.
    class == AddressClass::Public
        && is_own(AddressClass::Loopback, port)
        && own_address(ip)
        && is_own(AddressClass::LocalNetwork, port)
}

/// Keeps one port in the set until it is dropped.
#[derive(Debug)]
pub struct ListenerGuard {
    port: u16,
    reachable_from_network: bool,
}

impl ListenerGuard {
    fn new(address: SocketAddr) -> Self {
        let port = address.port();
        let reachable_from_network = !is_loopback_bind(address.ip());
        let mut guard = ports();
        let entry = guard
            .get_or_insert_with(HashMap::new)
            .entry(port)
            .or_default();
        entry.listeners += 1;
        entry.reachable_from_network += usize::from(reachable_from_network);
        Self {
            port,
            reachable_from_network,
        }
    }
}

/// A bind to a loopback address (`127.0.0.0/8`, `::1`, or `::ffff:127.x`) is reachable from this
/// device only; the unspecified address and every other address are reachable from the network.
fn is_loopback_bind(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let mut guard = ports();
        let Some(map) = guard.as_mut() else { return };
        let Some(entry) = map.get_mut(&self.port) else {
            return;
        };
        entry.listeners = entry.listeners.saturating_sub(1);
        if self.reachable_from_network {
            entry.reachable_from_network = entry.reachable_from_network.saturating_sub(1);
        }
        if entry.listeners == 0 {
            map.remove(&self.port);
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

/// Binds a tokio listener and records its port (the one the OS chose for port 0) and whether it
/// is bound to a loopback address only.
pub async fn bind_tcp<A: tokio::net::ToSocketAddrs>(address: A) -> io::Result<OwnListener> {
    let listener = tokio::net::TcpListener::bind(address).await?;
    let guard = ListenerGuard::new(listener.local_addr()?);
    Ok(Owned {
        listener,
        _guard: guard,
    })
}

/// Binds a blocking listener and records its port.
pub fn bind_std<A: std::net::ToSocketAddrs>(address: A) -> io::Result<OwnStdListener> {
    let listener = std::net::TcpListener::bind(address)?;
    let guard = ListenerGuard::new(listener.local_addr()?);
    Ok(Owned {
        listener,
        _guard: guard,
    })
}

#[cfg(test)]
#[path = "host_listeners_tests.rs"]
mod tests;
