//! Which address a `web` request may reach (spec 123 US3, research R2, R2b, R12): the host
//! resolves the name itself, classifies every address with [`AddressClass`], keeps the ones a
//! grant of the extension covers and connects to exactly those. A grant for `*.example.org`
//! therefore never reaches `127.0.0.1` or a device of the own network, however the name resolves,
//! redirects or changes between two lookups, and a port HaexVault itself listens on is refused
//! under every grant.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use reqwest::Client;
use serde_json::json;
use uuid::Uuid;

use super::error::{BridgeError, ExtensionErrorCode};
use super::host::ExtensionHost;
use super::permissions::address_grant::{class_of_host, literal_ip};
use super::permissions::store::candidates;
use super::permissions::{Action, Decision, Permission, PermissionKind, WebRequest};
use super::web::{check, decide};
use crate::host_listeners::is_own;
use crate::net_class::AddressClass;
use crate::vault_gate::VaultDb;

/// Clients kept for names resolved to a fixed set of addresses (research R2b).
const CLIENT_CACHE_SIZE: usize = 64;
/// A cached client unused for this long is dropped.
const CLIENT_IDLE: Duration = Duration::from_secs(60);

/// Looks up the addresses of a name. The default asks the system; tests answer by themselves.
pub trait AddressResolver: Send + Sync {
    fn lookup(&self, host: &str, port: u16)
        -> impl Future<Output = io::Result<Vec<IpAddr>>> + Send;
}

/// The system's resolver.
pub struct SystemResolver;

impl AddressResolver for SystemResolver {
    async fn lookup(&self, host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
        let found = tokio::net::lookup_host((host, port)).await?;
        Ok(found.map(|address| address.ip()).collect())
    }
}

/// The check after the connection: `peer` is the address the client actually connected to. A
/// listener of the host can start between [`Gate::vet`] and the connect; its port is then
/// refused here, before the answer is read or a redirect is followed, so the extension never
/// sees what that service replied. It cannot undo that the request reached the service: only a
/// check inside the connector could, and the client has none (see the spec, FR-015).
pub(super) fn refuse_own_peer(
    action: &Action,
    peer: Option<SocketAddr>,
) -> Result<(), BridgeError> {
    match peer {
        Some(peer) if is_own(AddressClass::of_ip(peer.ip()), peer.port()) => {
            Err(refused_address(action))
        }
        _ => Ok(()),
    }
}

/// The addresses a request may connect to, all checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vetted {
    /// The addresses to connect to, in the order they were found; never empty.
    pub addresses: Vec<IpAddr>,
    /// The host was an IP literal: nothing was resolved.
    pub literal: bool,
}

/// What a request is checked against: the grants of the extension on this device.
pub struct Gate<'a, R> {
    pub grants: &'a [Permission],
    pub device: Uuid,
    pub resolver: &'a R,
}

/// The `web` permissions of an extension on this device: remembered and held in memory.
pub(super) fn grants_of(
    db: &VaultDb,
    host: &ExtensionHost,
    extension_id: Uuid,
    device: Uuid,
) -> Result<Vec<Permission>, BridgeError> {
    let mut grants = db
        .read_blocking(move |q| {
            candidates(q, extension_id, PermissionKind::Web, device).map_err(Into::into)
        })
        .map_err(|_| BridgeError::new(ExtensionErrorCode::Database, "database unavailable"))?;
    grants.extend(
        host.permissions
            .temporary(extension_id, PermissionKind::Web),
    );
    Ok(grants)
}

/// The class a request has before any lookup: that of an IP literal, loopback for `localhost`,
/// else public. Used where the host does not connect itself (opening in the browser, asking).
pub fn class_without_lookup(request: &WebRequest) -> AddressClass {
    class_of_host(&request.host).unwrap_or(AddressClass::Public)
}

/// The name of a class that is not public, as the question carries it.
pub(super) fn address_class_name(class: AddressClass) -> Option<&'static str> {
    match class {
        AddressClass::Loopback => Some("loopback"),
        AddressClass::LocalNetwork => Some("localNetwork"),
        AddressClass::Public => None,
    }
}

fn default_port(request: &WebRequest) -> u16 {
    request
        .port
        .unwrap_or(if request.scheme == "https" { 443 } else { 80 })
}

/// The one answer for an address HaexVault refuses without a question. It is the same text for a
/// port the host listens on as for any other refused address, so it does not say which service
/// is there (FR-015).
pub(super) fn refused_address(action: &Action) -> BridgeError {
    BridgeError::new(ExtensionErrorCode::PermissionDenied, "address not allowed").with_details(
        json!({
            "resourceType": "web",
            "action": action.as_string(),
            "reason": "refused_address",
        }),
    )
}

impl<R: AddressResolver> Gate<'_, R> {
    fn decide(&self, action: &Action, request: &WebRequest) -> Decision {
        decide(self.grants, self.device, action, request)
    }

    /// Whether any grant of the extension could allow this request for some class. A name is
    /// only looked up once one does: without it nothing is resolved, so an extension cannot send
    /// names into the DNS without a permission, and a name that only denials mention (a refused
    /// `GET *`, a refused loopback row) is not sent to the resolver either (FR-013). The cost is
    /// that a denial for a class the name would only reach after a lookup is answered as the
    /// public-class refusal or question; it never turns a denial into an allowance.
    fn could_allow(&self, action: &Action, request: &WebRequest) -> bool {
        [
            AddressClass::Public,
            AddressClass::Loopback,
            AddressClass::LocalNetwork,
        ]
        .into_iter()
        .any(|class| self.decide(action, &request.with_class(class)) == Decision::Allow)
    }

    async fn addresses(
        &self,
        action: &Action,
        request: &WebRequest,
    ) -> Result<(Vec<IpAddr>, bool), BridgeError> {
        if let Some(ip) = literal_ip(&request.host) {
            return Ok((vec![ip], true));
        }
        if AddressClass::of_host_name(&request.host).is_some() {
            // `localhost` is this computer by name (RFC 6761): no lookup, and no hosts file or
            // resolver can point it elsewhere.
            return Ok((
                vec![
                    IpAddr::V4(Ipv4Addr::LOCALHOST),
                    IpAddr::V6(Ipv6Addr::LOCALHOST),
                ],
                false,
            ));
        }
        if !self.could_allow(action, request) {
            // The ordinary question (or denial) for a public address; nothing is resolved before
            // it.
            return Err(self.refusal(action, request, AddressClass::Public));
        }
        let found = self
            .resolver
            .lookup(&request.host, default_port(request))
            .await
            .map_err(|_| {
                BridgeError::new(ExtensionErrorCode::Web, "could not resolve the address")
            })?;
        if found.is_empty() {
            return Err(BridgeError::new(
                ExtensionErrorCode::Web,
                "could not resolve the address",
            ));
        }
        Ok((found, false))
    }

    /// Checks `request` for `action` and returns the addresses it may connect to: those whose
    /// class a grant covers. A refusal is the 1004 question for the class of the addresses that
    /// had no grant, the 1002 denial, or [`refused_address`].
    pub async fn vet(&self, action: &Action, request: &WebRequest) -> Result<Vetted, BridgeError> {
        let (found, literal) = self.addresses(action, request).await?;
        let port = default_port(request);
        let mut kept = Vec::new();
        let mut denied: Option<AddressClass> = None;
        let mut ask: Option<AddressClass> = None;
        for ip in found {
            let class = AddressClass::of_ip(ip);
            if is_own(class, port) {
                continue;
            }
            match self.decide(action, &request.with_class(class)) {
                Decision::Allow => kept.push(ip),
                Decision::Deny => denied = Some(class),
                Decision::Prompt => {
                    ask = match ask {
                        Some(AddressClass::Public) => ask,
                        _ => Some(class),
                    }
                }
            }
        }
        if !kept.is_empty() {
            return Ok(Vetted {
                addresses: kept,
                literal,
            });
        }
        // A denial wins; else the question for the class that had no grant; else every address
        // was one of the host's own ports.
        match denied.or(ask) {
            Some(class) => Err(self.refusal(action, request, class)),
            None => Err(refused_address(action)),
        }
    }

    /// The 1004 question for `class` or the 1002 denial, as [`check`] builds it. An address no
    /// answer could be stored for is refused instead of asked.
    fn refusal(&self, action: &Action, request: &WebRequest, class: AddressClass) -> BridgeError {
        check(self.grants, self.device, action, &request.with_class(class))
            .err()
            .unwrap_or_else(|| refused_address(action))
    }

    /// The client that connects to `vetted` only: for a name, one whose resolution is fixed to
    /// the vetted addresses, so a second answer of the DNS is never used (US3 scenario 3). `host`
    /// is the host of the URL the client will request, in the spelling the URL has (`app.example.org.`
    /// keeps its dot): the override is an exact match on that spelling, and a client pinned under
    /// another spelling would resolve the name itself.
    pub fn client(&self, host: &str, vetted: &Vetted) -> Client {
        if vetted.literal {
            return super::web::shared_client().clone();
        }
        cached_client(host, &vetted.addresses)
    }
}

type ClientKey = (String, Vec<IpAddr>);

fn cache() -> &'static Mutex<HashMap<ClientKey, (Client, Instant)>> {
    static CACHE: OnceLock<Mutex<HashMap<ClientKey, (Client, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// A client per `(host, addresses)`, so repeated requests to one host keep their connections; the
/// key holds the addresses only, never the extension (research R2b).
fn cached_client(host: &str, addresses: &[IpAddr]) -> Client {
    let mut key_addresses = addresses.to_vec();
    key_addresses.sort();
    let key = (host.to_ascii_lowercase(), key_addresses);
    let mut map = cache().lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    map.retain(|_, (_, used)| now.duration_since(*used) < CLIENT_IDLE);
    if let Some((client, used)) = map.get_mut(&key) {
        *used = now;
        return client.clone();
    }
    if map.len() >= CLIENT_CACHE_SIZE {
        if let Some(oldest) = map
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(key, _)| key.clone())
        {
            map.remove(&oldest);
        }
    }
    let sockets: Vec<SocketAddr> = addresses.iter().map(|ip| SocketAddr::new(*ip, 0)).collect();
    let client = super::web::client_builder()
        .resolve_to_addrs(&key.0, &sockets)
        .build()
        .expect("the HTTP client of extensions builds with static settings");
    map.insert(key, (client.clone(), now));
    client
}

#[cfg(test)]
#[path = "web_address_tests.rs"]
mod tests;
