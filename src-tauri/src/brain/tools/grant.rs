//! The vault's own grant for fetching, the second check of haex-brain's host-ports rule 3 beside
//! the brain's permitted sources: a source on the network may be fetched only when the agent
//! profile of the turn's model gives its website in the browser rights group, listed or through the
//! level for all websites (owner decision 2026-12-19). A local file reaches no network and needs no
//! grant. The check sits in front of the brain's `PermitPort`, so a source the profile does not give
//! counts as not permitted: `ask` delivers an expired claim with its warning, `verify` and
//! `propose` refuse, and nothing is fetched.
//!
//! A profile that only reads `knowledge.read` fetches nothing either: `ask` would record what it
//! found, so it delivers an expired claim with its warning instead.

use std::collections::BTreeSet;

use brain_core::ports::{PermitPort, PortResult};
use url::Url;

use crate::agent_browser::sites::{check_document, Verdict};
use crate::mcp_server::grants::BrowserRights;

/// Whether the source at `locator` reaches the network: an address with a scheme other than
/// `file`. A path, also a Windows path with its drive letter, does not.
fn reaches_network(locator: &str) -> bool {
    Url::parse(locator.trim()).is_ok_and(|url| url.scheme().len() > 1 && url.scheme() != "file")
}

/// Whether the browser rights `browser` let the assistant fetch `locator`; no group gives nothing
/// on the network. A blocked website is never given, and only `http` and `https` can be.
pub fn granted(browser: Option<&BrowserRights>, locator: &str) -> bool {
    if !reaches_network(locator) {
        return true;
    }
    browser.is_some_and(|rights| {
        check_document(
            locator.trim(),
            &rights.sites,
            rights.all,
            &BTreeSet::new(),
            false,
        ) == Verdict::Go
    })
}

/// The brain's permit with the profile's grant in front of it.
pub struct GrantedPermit<'a> {
    /// Whether the profile may write in the scope of this call. A fetch records what it found, so
    /// without it nothing is fetched, local files included (haex-brain FR-090).
    pub may_record: bool,
    pub permit: &'a dyn PermitPort,
    pub browser: Option<&'a BrowserRights>,
}

impl PermitPort for GrantedPermit<'_> {
    fn is_permitted(&self, locator: &str) -> PortResult<bool> {
        Ok(self.may_record
            && granted(self.browser, locator)
            && self.permit.is_permitted(locator)?)
    }
}
