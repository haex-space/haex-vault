//! Which kind of network an address lies in (spec 123, research R3, FR-011): the one place that
//! tells this device, the person's own network and everything else apart. An extension's `web`
//! request is classified by the address the host would connect to, never by the spelling of the
//! name; a name only decides the class of a *grant* (`localhost`), never the class of a request.
//!
//! Pure: no resolver, no socket, no `cfg`, so every platform answers alike and the rules are
//! testable on Linux.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The class of one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddressClass {
    /// This device: `127.0.0.0/8`, `0.0.0.0/8` (a connect to `0.0.0.0` reaches this device),
    /// `::1` and `::`.
    Loopback,
    /// A device in the person's own network: private ranges, link-local, the shared space of
    /// carrier NAT and Tailscale (`100.64.0.0/10`), unique-local and link-local IPv6.
    LocalNetwork,
    /// Everything else: the internet.
    Public,
}

impl AddressClass {
    /// The class of `ip`. An IPv4-mapped address (`::ffff:a.b.c.d`) has the class of the IPv4
    /// address it carries: the kernel delivers it as that address. A translated form (NAT64
    /// `64:ff9b::/96`, the deprecated IPv4-compatible form) is classed by the IPv4 address it
    /// carries too, except that a carried loopback or unspecified address is `LocalNetwork`: a
    /// gateway translates the packet away from this device, so it is never "a program on this
    /// computer" (spec 123 FR-011).
    pub fn of_ip(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::of_v4(v4),
            IpAddr::V6(v6) => match embedded_ipv4(v6) {
                Some(Embedded::Mapped(v4)) => Self::of_v4(v4),
                Some(Embedded::Translated(v4)) => match Self::of_v4(v4) {
                    Self::Loopback => Self::LocalNetwork,
                    other => other,
                },
                None => Self::of_v6(v6),
            },
        }
    }

    /// The class a host name stands for before any lookup: `localhost` (with or without a
    /// trailing dot) and every name below `.localhost` (RFC 6761). Every other name is `None`:
    /// only the address it resolves to decides.
    pub fn of_host_name(name: &str) -> Option<Self> {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        (name == "localhost" || name.ends_with(".localhost")).then_some(Self::Loopback)
    }

    fn of_v4(ip: Ipv4Addr) -> Self {
        let [a, b, ..] = ip.octets();
        if a == 127 || a == 0 {
            Self::Loopback
        } else if ip.is_private() || ip.is_link_local() || (a == 100 && b & 0xc0 == 64) {
            Self::LocalNetwork
        } else {
            Self::Public
        }
    }

    fn of_v6(ip: Ipv6Addr) -> Self {
        let first = ip.segments()[0];
        if ip.is_loopback() || ip.is_unspecified() {
            Self::Loopback
        } else if first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 || first & 0xffc0 == 0xfec0 {
            // Unique-local `fc00::/7`, link-local `fe80::/10` and the deprecated site-local
            // `fec0::/10`, which a network may still use.
            Self::LocalNetwork
        } else {
            Self::Public
        }
    }
}

/// How an IPv6 address carries an IPv4 address.
enum Embedded {
    /// `::ffff:a.b.c.d`: delivered by this device's own stack as the IPv4 address.
    Mapped(Ipv4Addr),
    /// NAT64 `64:ff9b::/96` (RFC 6052) and the deprecated `::a.b.c.d` (not `::` and not `::1`,
    /// which are addresses of their own): forwarded to the IPv4 address by a translator.
    Translated(Ipv4Addr),
}

fn embedded_ipv4(ip: Ipv6Addr) -> Option<Embedded> {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return Some(Embedded::Mapped(mapped));
    }
    let segments = ip.segments();
    let low = || {
        let [.., a, b, c, d] = ip.octets();
        Ipv4Addr::new(a, b, c, d)
    };
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(Embedded::Translated(low()));
    }
    (segments[..6] == [0; 6] && !ip.is_unspecified() && !ip.is_loopback())
        .then(|| Embedded::Translated(low()))
}

#[cfg(test)]
#[path = "net_class_tests.rs"]
mod tests;
