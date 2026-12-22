//! The address class of a `web` target (spec 123 R4, data-model.md "Target text of the `web`
//! kind"): a grant names the kind of address it is for, so a domain or `*` grant never reaches
//! this computer or the own network.
//!
//! The class is the marker (`loopback+`, `lan+`) in front of the scheme, else the class of an IP
//! literal host, else loopback for `localhost` and `*.localhost`, else public. The stored text of
//! every grant from before this feature has no marker, so it reads as it always did and is public
//! unless its host is a literal or `localhost`: no migration.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::model::PermissionKind;
use super::target::{parse_host_pattern, HostPattern, Target, UrlPattern};
use crate::net_class::AddressClass;

/// How the port of a URL target matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortPattern {
    /// Only the default port of the scheme.
    Default,
    /// Exactly this port.
    Exact(u16),
    /// Every port of the host (`:*`), only for a target that is not public.
    Any,
}

impl PortPattern {
    /// Whether a request to `port` (`None`: the default port) falls under this pattern.
    pub fn matches(self, port: Option<u16>) -> bool {
        match self {
            Self::Default => port.is_none(),
            Self::Exact(own) => port == Some(own),
            Self::Any => true,
        }
    }
}

/// Whether a grant of class `grant` covers a request whose address has class `request`: only the
/// same class. A public grant never covers another class (FR-014).
pub fn class_covers(grant: AddressClass, request: AddressClass) -> bool {
    grant == request
}

/// The hosts that name this computer's loopback interface in an address: a grant for one of them
/// covers the others (spec 123 FR-012), with scheme, port and path still compared. Other
/// loopback spellings (`127.0.0.2`, `*.localhost`, `[::ffff:7f00:1]`) are not part of the set.
const LOOPBACK_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// Whether a grant for `pattern` covers a request for `host` because both are in the loopback set.
pub fn same_loopback_host(pattern: &HostPattern, host: &str) -> bool {
    matches!(pattern, HostPattern::Exact(own) if LOOPBACK_HOSTS.contains(&own.as_str()))
        && LOOPBACK_HOSTS.contains(&host)
}

/// The marker text of a class; `None` for public, which has none.
pub fn marker_of(class: AddressClass) -> Option<&'static str> {
    match class {
        AddressClass::Loopback => Some("loopback+"),
        AddressClass::LocalNetwork => Some("lan+"),
        AddressClass::Public => None,
    }
}

/// What a `web` target says about where it points, for the dialogs that show it (spec 123 US2):
/// the class of address when it is not public, and whether it covers every port of the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AddressNote {
    pub class: Option<AddressClass>,
    pub all_ports: bool,
}

impl AddressNote {
    /// The note of `target` of `kind`; empty for any other kind and for a public or unreadable
    /// target.
    pub fn of(kind: PermissionKind, target: &str) -> Self {
        match Target::parse(kind, target) {
            Some(Target::Url(pattern)) if pattern.class != AddressClass::Public => Self {
                class: Some(pattern.class),
                all_ports: pattern.port == PortPattern::Any,
            },
            _ => Self::default(),
        }
    }

    /// The class as the dialogs name it: `loopback` or `localNetwork`.
    pub fn class_name(self) -> Option<String> {
        match self.class? {
            AddressClass::Loopback => Some("loopback".to_owned()),
            AddressClass::LocalNetwork => Some("localNetwork".to_owned()),
            AddressClass::Public => None,
        }
    }
}

/// The IP address `host` is, if it is a literal: dotted IPv4 or an IPv6 address in brackets, as
/// `url` writes them.
pub fn literal_ip(host: &str) -> Option<IpAddr> {
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return inner.parse::<Ipv6Addr>().ok().map(IpAddr::V6);
    }
    host.parse::<Ipv4Addr>().ok().map(IpAddr::V4)
}

/// The class a host stands for without any lookup: that of an IP literal, loopback for
/// `localhost` and `*.localhost`, else `None`.
pub fn class_of_host(host: &str) -> Option<AddressClass> {
    match literal_ip(host) {
        Some(ip) => Some(AddressClass::of_ip(ip)),
        None => AddressClass::of_host_name(host),
    }
}

/// The class a host pattern stands for without any lookup.
fn class_of_pattern(host: &HostPattern) -> Option<AddressClass> {
    match host {
        HostPattern::Exact(host) => class_of_host(host),
        HostPattern::Subdomains(domain) | HostPattern::DomainAndSubdomains(domain) => {
            AddressClass::of_host_name(domain)
        }
    }
}

/// Parses `[class+]scheme://host[:port]/path[*]`. A target the grammar does not accept, or whose
/// marker contradicts its own host (`lan+http://127.0.0.1/`), is absent (spec 017 FR-022).
pub fn parse_url_target(value: &str) -> Option<UrlPattern> {
    let (marker, rest) = match value.split_once('+') {
        Some((marker, rest)) if !marker.contains("://") => (Some(marker), rest),
        _ => (None, value),
    };
    let marked = match marker {
        None => None,
        Some("loopback") => Some(AddressClass::Loopback),
        Some("lan") => Some(AddressClass::LocalNetwork),
        Some(_) => return None,
    };
    let (scheme, rest) = rest.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (host, port) = split_authority(authority)?;
    let host = host_pattern(host)?;
    let implied = class_of_pattern(&host);
    let class = match (marked, implied) {
        (Some(marked), Some(implied)) if marked != implied => return None,
        (Some(marked), _) => marked,
        (None, Some(implied)) => implied,
        (None, None) => AddressClass::Public,
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = match port {
        None => PortPattern::Default,
        Some("*") if class != AddressClass::Public => PortPattern::Any,
        Some(port) => match port.parse::<u16>().ok()? {
            port if port == default_port => PortPattern::Default,
            port => PortPattern::Exact(port),
        },
    };
    let (path, path_prefix) = match path.strip_suffix('*') {
        Some(prefix) => (prefix, true),
        None => (path, false),
    };
    Some(UrlPattern {
        scheme: scheme.to_owned(),
        host,
        port,
        path: path.to_owned(),
        path_prefix,
        class,
    })
}

/// `host[:port]`, with an IPv6 host in brackets; the port is returned as written.
fn split_authority(authority: &str) -> Option<(&str, Option<&str>)> {
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        let (host, rest) = authority.split_at(end + 1);
        return match rest {
            "" => Some((host, None)),
            rest => Some((host, Some(rest.strip_prefix(':')?))),
        };
    }
    Some(match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    })
}

/// A host name, or an IP literal in its canonical spelling. A host made of digits and dots that
/// is no IPv4 address (`127.1`) is not understood: `url` would write it as another address, so
/// the target could never match.
fn host_pattern(host: &str) -> Option<HostPattern> {
    if host.starts_with('[') {
        // The spelling `url` gives a request host (`[::ffff:7f00:1]`, not Rust's own).
        let url = reqwest::Url::parse(&format!("http://{host}/")).ok()?;
        return match url.host()? {
            url::Host::Ipv6(_) => Some(HostPattern::Exact(url.host_str()?.to_owned())),
            _ => None,
        };
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(HostPattern::Exact(ip.to_string()));
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    parse_host_pattern(host, false)
}

impl UrlPattern {
    /// The canonical stored text: the class marker when the class is not public, then the origin
    /// and the path.
    pub fn text(&self) -> String {
        let marker = marker_of(self.class).unwrap_or("");
        let host = match &self.host {
            HostPattern::Exact(host) | HostPattern::DomainAndSubdomains(host) => host.clone(),
            HostPattern::Subdomains(domain) => format!("*.{domain}"),
        };
        let port = match self.port {
            PortPattern::Default => String::new(),
            PortPattern::Exact(port) => format!(":{port}"),
            PortPattern::Any => ":*".to_owned(),
        };
        let star = if self.path_prefix { "*" } else { "" };
        format!("{marker}{}://{host}{port}{}{star}", self.scheme, self.path)
    }
}
