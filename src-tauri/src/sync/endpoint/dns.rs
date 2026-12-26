//! How an endpoint finds the address of an iroh relay.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use iroh::dns::{Builder, DnsResolver, NameserverConfig};

/// Quad9, the default of the agent browser too.
const QUAD9_V4: IpAddr = IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9));
const QUAD9_V6: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2620, 0xfe, 0, 0, 0, 0, 0, 0xfe));

/// The system's name servers, and Quad9 when none of them answers. Without a fallback of our own
/// iroh asks Cloudflare, Google and Quad9 then, and haex-vault sends nothing to Google.
pub(in crate::sync) fn dns_resolver() -> DnsResolver {
    builder().build()
}

fn builder() -> Builder {
    DnsResolver::builder()
        .with_system_defaults()
        .fallback_nameserver_configs([
            NameserverConfig::udp(QUAD9_V4),
            NameserverConfig::udp(QUAD9_V6),
            // For a network that blocks port 53. Not HTTPS: the resolver speaks HTTP/1.1 there, which
            // Quad9 refuses (505).
            NameserverConfig::tls(QUAD9_V4).with_tls_server_name("dns.quad9.net"),
        ])
}

#[cfg(test)]
#[path = "dns_tests.rs"]
mod tests;
