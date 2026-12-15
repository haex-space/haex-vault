//! What kinds of direct addresses a device offers, for the diagnostic log (spec 106, FR-009).
//!
//! A relay path that never becomes direct can have many causes; one of them is that the addresses
//! one side offers are not the ones the other side can reach (a phone offers its mobile network
//! and its Wi-Fi, a desktop its Docker bridges). The log must tell those apart without naming an
//! address (spec 098: no key, no address, no host name), so an address becomes a class here and
//! only the counts per class are written.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// How many addresses of each class a device offers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AddressClasses {
    /// `10/8`, `172.16/12`, `192.168/16`: a home network, but also a mobile carrier's.
    private_v4: usize,
    /// `100.64/10`: carrier-grade NAT or an overlay network.
    shared_v4: usize,
    /// Any other IPv4 address that is not loopback or link-local.
    public_v4: usize,
    /// `fe80::/10`.
    link_local_v6: usize,
    /// `fc00::/7`.
    unique_local_v6: usize,
    /// Any other IPv6 address that is not loopback.
    public_v6: usize,
    /// Loopback, unspecified and `169.254/16`.
    other: usize,
}

impl AddressClasses {
    /// The classes of `addrs`.
    pub fn of<'a>(addrs: impl IntoIterator<Item = &'a SocketAddr>) -> Self {
        let mut classes = Self::default();
        for addr in addrs {
            *classes.slot(addr.ip()) += 1;
        }
        classes
    }

    /// The count that `ip` belongs to.
    fn slot(&mut self, ip: IpAddr) -> &mut usize {
        match ip {
            IpAddr::V4(v4) => self.slot_v4(v4),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(mapped) => self.slot_v4(mapped),
                None => self.slot_v6(v6),
            },
        }
    }

    fn slot_v4(&mut self, ip: Ipv4Addr) -> &mut usize {
        let octets = ip.octets();
        if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() {
            &mut self.other
        } else if ip.is_private() {
            &mut self.private_v4
        } else if octets[0] == 100 && octets[1] & 0xc0 == 64 {
            &mut self.shared_v4
        } else {
            &mut self.public_v4
        }
    }

    fn slot_v6(&mut self, ip: Ipv6Addr) -> &mut usize {
        let first = ip.segments()[0];
        if ip.is_loopback() || ip.is_unspecified() {
            &mut self.other
        } else if first & 0xffc0 == 0xfe80 {
            &mut self.link_local_v6
        } else if first & 0xfe00 == 0xfc00 {
            &mut self.unique_local_v6
        } else {
            &mut self.public_v6
        }
    }

    /// The class of one address, in the words of [`Self::describe`] without the count.
    pub fn class_name(addr: &SocketAddr) -> &'static str {
        let one = Self::of([addr]);
        one.entries()
            .iter()
            .find(|(count, _)| *count > 0)
            .map_or("other", |(_, name)| name)
    }

    /// How many addresses there are.
    pub fn total(&self) -> usize {
        self.entries().iter().map(|(count, _)| count).sum()
    }

    fn entries(&self) -> [(usize, &'static str); 7] {
        [
            (self.private_v4, "private IPv4"),
            (self.shared_v4, "shared-space IPv4"),
            (self.public_v4, "public IPv4"),
            (self.link_local_v6, "link-local IPv6"),
            (self.unique_local_v6, "unique-local IPv6"),
            (self.public_v6, "public IPv6"),
            (self.other, "other"),
        ]
    }

    /// The counts in words, for example `2 private IPv4, 1 public IPv6`; `none` for no address.
    pub fn describe(&self) -> String {
        let parts: Vec<String> = self
            .entries()
            .iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, name)| format!("{count} {name}"))
            .collect();
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(", ")
        }
    }
}

#[cfg(test)]
#[path = "address_classes_tests.rs"]
mod tests;
