//! The extensions that deliver suites to the self-test (spec 111 R7, contracts/test-extension.md).
//!
//! An extension counts when it is installed, switched on and startable on this device, its manifest
//! declares the tool `selftest_run` with the effect of a read, and lists at least one suite in
//! `selftest.suites`. A tool that changes or destroys something is never run by the self-test,
//! whatever the extension calls it: the person did not confirm it for this.

use uuid::Uuid;

use crate::error::Result;
use crate::extensions::agent_tools::defs::ExtensionToolDef;
use crate::extensions::bundle::{SelftestSuite, ToolEffect};
use crate::extensions::ids::TablePrefix;
use crate::extensions::registry::list::effective_manifest;
use crate::storage::query::Query;

/// The tool the app calls, once per suite.
pub const TOOL: &str = "selftest_run";
/// The extension's own table of results, in its prefix (ADR 0008).
pub const TABLE: &str = "selftest_results_no_sync";

/// An extension that delivers suites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestExtension {
    pub id: Uuid,
    /// The manifest `name`.
    pub name: String,
    /// The title the person sees.
    pub title: String,
    /// The signer's public key (hex).
    pub public_key: String,
    /// The suites it lists, in manifest order.
    pub suites: Vec<SelftestSuite>,
    /// What a call of [`TOOL`] needs.
    pub def: ExtensionToolDef,
    /// The full name of its table of results.
    pub table: String,
}

/// The extensions of the vault that deliver suites on `device`.
pub fn find(q: &mut impl Query, device: Uuid) -> Result<Vec<TestExtension>> {
    let ids = q.query_map(
        "SELECT e.id FROM extensions e \
         LEFT JOIN extension_device_status s \
           ON s.extension_id = e.id AND s.vault_device_uuid = ?1 \
         WHERE e.state = 'installed' AND e.enabled = 1 \
           AND (s.status IS NULL OR s.status = 'ready') \
         ORDER BY e.name",
        &[&device.to_string()],
        |r| r.get::<_, String>(0),
    )?;
    let mut found = Vec::new();
    for id in ids {
        let Ok(id) = Uuid::parse_str(&id) else {
            continue;
        };
        let Some((_, manifest)) = effective_manifest(q, id)? else {
            continue;
        };
        let Some(tool) = manifest
            .tools
            .iter()
            .find(|tool| tool.name == TOOL && tool.effect == ToolEffect::Read)
        else {
            continue;
        };
        if manifest.selftest_suites.is_empty() {
            continue;
        }
        let title = manifest.title().to_owned();
        let prefix = TablePrefix {
            public_key: manifest.public_key.clone(),
            name: manifest.name.clone(),
        };
        found.push(TestExtension {
            id,
            name: manifest.name.as_str().to_owned(),
            title: title.clone(),
            public_key: manifest.public_key.as_str().to_owned(),
            suites: manifest.selftest_suites.clone(),
            def: ExtensionToolDef {
                extension_id: id,
                extension_title: title,
                extension_description: manifest.description.clone(),
                tool: tool.clone(),
                model_name: format!("x_selftest_{}", tool.name),
                always_ask: false,
                dev: false,
                namesake_key: None,
            },
            table: format!("{prefix}{TABLE}"),
        });
    }
    Ok(found)
}
