//! The `Network` domain: only to keep a page's service worker out of its requests. A request a
//! service worker answers or sends never reaches the page's `Fetch` interception, so it would pass
//! both the website check and the blocklist (spec 065 FR-047).

use serde_json::json;

use super::Connection;
use crate::agent_browser::error::Result;

/// `Network.setBypassServiceWorker` for `session`, with the domain on so it takes effect, keeping
/// no response bodies. Both commands are sent before the first reply is awaited, so a caller can
/// join this with the command that lets a waiting target go on.
pub async fn bypass_service_workers(connection: &Connection, session: &str) -> Result<()> {
    let enable = connection.call(
        "Network.enable",
        json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 }),
        Some(session),
    );
    let bypass = connection.call(
        "Network.setBypassServiceWorker",
        json!({ "bypass": true }),
        Some(session),
    );
    let (enabled, bypassed) = tokio::join!(enable, bypass);
    enabled?;
    bypassed.map(drop)
}
