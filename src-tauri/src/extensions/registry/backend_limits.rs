//! The stored limits of an extension's backend (spec 129, table `extension_backend_limits`): the
//! request the user confirmed, for every device, and the user's own value per device. Only
//! haex-vault's own window changes them.

use haex_crdt::rusqlite::{params, Row};
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::backend::effective::{
    memory_ceiling, resolve_bounds, MIB, MIN_MEMORY_MIB, WALL_CLOCK_MS,
};
use crate::extensions::backend::limits::RunBounds;
use crate::extensions::backend::source::signed_manifest;
use crate::extensions::bundle::manifest::BackendResources;
use crate::extensions::ids::backend_limits_id;
use crate::extensions::registry::effective::effective_bundle;
use crate::identity::VAULT_SCOPE_UUID;
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

/// One of the values a user can set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum BackendLimitField {
    WallClockMs,
    MemoryMib,
}

/// The request the user confirmed for an extension; empty when none was.
pub fn confirmed(q: &mut impl Query, extension_id: Uuid) -> Result<BackendResources> {
    row(q, extension_id, VAULT_SCOPE_UUID)
}

/// The user's own values of `device`.
pub fn own(q: &mut impl Query, extension_id: Uuid, device: Uuid) -> Result<BackendResources> {
    row(q, extension_id, device)
}

/// The values of one row; a value that cannot be read is 0, which is out of every range and so
/// gives the default.
fn row(q: &mut impl Query, extension_id: Uuid, device: Uuid) -> Result<BackendResources> {
    let value = |r: &Row<'_>, index| match r.get::<_, Option<i64>>(index) {
        Ok(stored) => stored.map(|v| u64::try_from(v).unwrap_or(0)),
        Err(_) => Some(0),
    };
    let found = q.query_row(
        "SELECT wall_clock_ms, memory_mib FROM extension_backend_limits WHERE id = ?1",
        &[&backend_limits_id(extension_id, device).to_string()],
        |r| {
            Ok(BackendResources {
                wall_clock_ms: value(r, 0),
                memory_mib: value(r, 1),
                fuel: None,
            })
        },
    )?;
    Ok(found.unwrap_or_default())
}

/// Writes the row of an extension and device; without any value there is no row.
fn store(
    tx: &mut CrdtTransaction<'_>,
    extension_id: Uuid,
    device: Uuid,
    values: BackendResources,
) -> haex_crdt::Result<()> {
    let id = backend_limits_id(extension_id, device).to_string();
    // A number SQLite cannot hold is above every ceiling either way.
    let column = |v: Option<u64>| v.map(|v| i64::try_from(v).unwrap_or(i64::MAX));
    let (wall_clock, memory) = (column(values.wall_clock_ms), column(values.memory_mib));
    if wall_clock.is_none() && memory.is_none() {
        tx.execute(
            "DELETE FROM extension_backend_limits WHERE id = ?1",
            params![id],
        )?;
        return Ok(());
    }
    let exists = tx
        .query_row(
            "SELECT COUNT(*) FROM extension_backend_limits WHERE id = ?1",
            params![id],
            |r| r.get::<_, i64>(0),
        )?
        .unwrap_or(0)
        > 0;
    let row = params![
        id,
        extension_id.to_string(),
        device.to_string(),
        wall_clock,
        memory
    ];
    if exists {
        tx.execute(
            "UPDATE extension_backend_limits SET extension_id = ?2, vault_device_uuid = ?3, \
             wall_clock_ms = ?4, memory_mib = ?5 WHERE id = ?1",
            row,
        )?;
    } else {
        tx.execute(
            "INSERT INTO extension_backend_limits (id, extension_id, vault_device_uuid, \
             wall_clock_ms, memory_mib) VALUES (?1, ?2, ?3, ?4, ?5)",
            row,
        )?;
    }
    Ok(())
}

/// Stores the request of the bundle being installed as the confirmed one; an empty request
/// removes it.
pub fn confirm_request(
    tx: &mut CrdtTransaction<'_>,
    extension_id: Uuid,
    request: BackendResources,
) -> haex_crdt::Result<()> {
    store(tx, extension_id, VAULT_SCOPE_UUID, request)
}

fn require_installed(tx: &mut CrdtTransaction<'_>, extension_id: Uuid) -> haex_crdt::Result<()> {
    let installed = tx
        .query_row(
            "SELECT COUNT(*) FROM extensions WHERE id = ?1 AND state = 'installed'",
            params![extension_id.to_string()],
            |r| r.get::<_, i64>(0),
        )?
        .unwrap_or(0)
        > 0;
    if !installed {
        return Err(HaexError::ExtensionNotFound.into());
    }
    Ok(())
}

/// Sets the given values for `device` and leaves the others; a value out of range is refused and
/// nothing is written.
pub fn set(
    db: &VaultDb,
    extension_id: Uuid,
    device: Uuid,
    values: BackendResources,
    total_ram_bytes: u64,
) -> Result<()> {
    let memory = MIN_MEMORY_MIB..=memory_ceiling(total_ram_bytes) / MIB;
    let out_of_bounds = |field| HaexError::InvalidInput {
        reason: format!("limit {field} out of bounds"),
    };
    if values
        .wall_clock_ms
        .is_some_and(|v| !WALL_CLOCK_MS.contains(&v))
    {
        return Err(out_of_bounds("wallClockMs"));
    }
    if values.memory_mib.is_some_and(|v| !memory.contains(&v)) {
        return Err(out_of_bounds("memoryMib"));
    }
    db.write_blocking(move |tx| {
        require_installed(tx, extension_id)?;
        let mut stored = own(tx, extension_id, device).map_err(haex_crdt::Error::from)?;
        stored.wall_clock_ms = values.wall_clock_ms.or(stored.wall_clock_ms);
        stored.memory_mib = values.memory_mib.or(stored.memory_mib);
        store(tx, extension_id, device, stored)
    })
}

/// Removes the own value of `device`; without `field`, both.
pub fn reset(
    db: &VaultDb,
    extension_id: Uuid,
    device: Uuid,
    field: Option<BackendLimitField>,
) -> Result<()> {
    db.write_blocking(move |tx| {
        require_installed(tx, extension_id)?;
        let mut stored = own(tx, extension_id, device).map_err(haex_crdt::Error::from)?;
        if field != Some(BackendLimitField::MemoryMib) {
            stored.wall_clock_ms = None;
        }
        if field != Some(BackendLimitField::WallClockMs) {
            stored.memory_mib = None;
        }
        store(tx, extension_id, device, stored)
    })
}

/// The two values as the settings and the install dialog show them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackendValues {
    #[ts(type = "number")]
    pub wall_clock_ms: u64,
    #[ts(type = "number")]
    pub memory_mib: u64,
}

/// What the install dialog shows of a backend's request (contracts/install-preview.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackendRequestView {
    #[ts(optional, type = "number")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall_clock_ms: Option<u64>,
    #[ts(optional, type = "number")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u64>,
    /// What the request gives on this device.
    pub effective: BackendValues,
    /// Either value is above the default.
    pub above_default: bool,
    /// The memory asked for is above this device's ceiling.
    pub throttled: bool,
    /// An update asks for more than was confirmed.
    pub raises: bool,
}

/// The request is above the confirmed one, or above the default where none was confirmed.
pub fn raises(request: BackendResources, confirmed: BackendResources) -> bool {
    let above = |asked: Option<u64>, confirmed: Option<u64>, default| {
        asked.is_some_and(|asked| asked > confirmed.unwrap_or(default))
    };
    above(
        request.wall_clock_ms,
        confirmed.wall_clock_ms,
        default_values().wall_clock_ms,
    ) || above(
        request.memory_mib,
        confirmed.memory_mib,
        default_values().memory_mib,
    )
}

fn values_of(bounds: RunBounds) -> BackendValues {
    BackendValues {
        wall_clock_ms: u64::try_from(bounds.wall_clock.as_millis()).unwrap_or(u64::MAX),
        memory_mib: bounds.memory_bytes as u64 / MIB,
    }
}

fn default_values() -> BackendValues {
    values_of(RunBounds::DEFAULT)
}

/// The view of a bundle's request on a device with `total_ram_bytes`; none without a request.
/// `raises` is for the caller to set: only an update can raise.
pub fn request_view(request: BackendResources, total_ram_bytes: u64) -> Option<BackendRequestView> {
    if request.wall_clock_ms.is_none() && request.memory_mib.is_none() {
        return None;
    }
    let ceiling_mib = memory_ceiling(total_ram_bytes) / MIB;
    Some(BackendRequestView {
        wall_clock_ms: request.wall_clock_ms,
        memory_mib: request.memory_mib,
        effective: values_of(resolve_bounds(
            BackendResources::default(),
            request,
            total_ram_bytes,
        )),
        above_default: raises(request, BackendResources::default()),
        throttled: request.memory_mib.is_some_and(|mib| mib > ceiling_mib),
        raises: false,
    })
}

/// Values that may be unset: a request, or the user's own of a device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackendOwnValues {
    #[ts(optional, type = "number")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_clock_ms: Option<u64>,
    #[ts(optional, type = "number")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u64>,
}

impl From<BackendResources> for BackendOwnValues {
    fn from(values: BackendResources) -> Self {
        Self {
            wall_clock_ms: values.wall_clock_ms,
            memory_mib: values.memory_mib,
        }
    }
}

impl From<BackendOwnValues> for BackendResources {
    fn from(values: BackendOwnValues) -> Self {
        Self {
            wall_clock_ms: values.wall_clock_ms,
            memory_mib: values.memory_mib,
            fuel: None,
        }
    }
}

/// The smallest and the largest value the user may set here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackendRange {
    #[ts(type = "[number, number]")]
    pub wall_clock_ms: [u64; 2],
    #[ts(type = "[number, number]")]
    pub memory_mib: [u64; 2],
}

/// What the settings show of an extension's backend on this device
/// (contracts/backend-limits-commands.md). Without a backend the other fields are empty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BackendLimitsView {
    pub has_backend: bool,
    /// What the manifest asks, as confirmed.
    pub request: BackendOwnValues,
    pub own: BackendOwnValues,
    pub effective: BackendValues,
    pub range: BackendRange,
    #[ts(type = "number")]
    pub memory_ceiling_mib: u64,
    /// The memory requested or set is above the ceiling.
    pub throttled: bool,
}

/// The limits of an installed extension's backend on `device`.
pub fn view(
    db: &VaultDb,
    extension_id: Uuid,
    device: Uuid,
    total_ram_bytes: u64,
) -> Result<BackendLimitsView> {
    db.read_blocking(move |q| {
        let installed = q
            .query_row(
                "SELECT COUNT(*) FROM extensions WHERE id = ?1 AND state = 'installed'",
                &[&extension_id.to_string()],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0)
            > 0;
        if !installed {
            return Err(HaexError::ExtensionNotFound.into());
        }
        let manifest = match effective_bundle(q, extension_id)? {
            Some(bundle) => signed_manifest(q, bundle.bundle_id)?,
            None => None,
        };
        if !manifest.is_some_and(|(_, manifest)| manifest.backend.is_some()) {
            return Ok(BackendLimitsView::default());
        }
        let request = confirmed(q, extension_id)?;
        let own = own(q, extension_id, device)?;
        let ceiling = memory_ceiling(total_ram_bytes) / MIB;
        Ok(BackendLimitsView {
            has_backend: true,
            request: request.into(),
            own: own.into(),
            effective: values_of(resolve_bounds(own, request, total_ram_bytes)),
            range: BackendRange {
                wall_clock_ms: [*WALL_CLOCK_MS.start(), *WALL_CLOCK_MS.end()],
                memory_mib: [MIN_MEMORY_MIB, ceiling],
            },
            memory_ceiling_mib: ceiling,
            throttled: own
                .memory_mib
                .or(request.memory_mib)
                .is_some_and(|mib| mib > ceiling),
        })
    })
}

#[cfg(test)]
#[path = "backend_limits_tests.rs"]
mod tests;
