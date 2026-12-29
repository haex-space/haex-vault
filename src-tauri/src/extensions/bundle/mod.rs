//! Extension bundles (`.xt`, format `haextension-bundle/2`).
//!
//! Every rule of the format (archive, paths, canonical JSON, signature, manifest, migrations) lives
//! in the crate `haex-bundle` of the vault-sdk, the one implementation the `haex` tool also uses
//! (research R3). haex-vault only calls it and maps its verdict to what the install dialog shows.

use serde::Serialize;
use ts_rs::TS;

use crate::error::HaexError;

pub mod manifest;
pub mod store;

pub use haex_bundle::format::limits;
pub use haex_bundle::{Migration, VerifiedBundle};
pub use manifest::{Manifest, ManifestTool, OpenerKind, SelftestSuite, ToolEffect};

/// Why a bundle was refused: the error kind of the format (`archive_invalid`, `file_mismatch`, …,
/// contracts/bundle-format.md) and, for entry-level errors and `file_mismatch`, the path inside the
/// bundle. haex-vault adds [`BundleRejection::FORBIDDEN_PERMISSION`] with the manifest's category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct BundleRejection {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// For [`BundleRejection::FORBIDDEN_PERMISSION`]: the category as the manifest names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub category: Option<String>,
}

impl BundleRejection {
    /// The manifest asks for a permission only the user grants when asked, never a manifest
    /// (spec 048 FR-037: access to encrypted folders).
    pub const FORBIDDEN_PERMISSION: &'static str = "forbidden_permission";
    /// The manifest's `backend` names an interface version this haex-vault does not run (spec 110).
    pub const BACKEND_WORLD_UNSUPPORTED: &'static str = "backend_world_unsupported";
    /// The `backend` component is not a valid component of the interface (spec 110).
    pub const BACKEND_COMPONENT_INVALID: &'static str = "backend_component_invalid";
    /// The `backend` asks for a run time haex-vault does not give (spec 129).
    pub const BACKEND_RESOURCES_OUT_OF_RANGE: &'static str = "backend_resources_out_of_range";

    pub fn new(kind: haex_bundle::ErrorKind) -> Self {
        Self {
            kind: kind.as_str().to_owned(),
            path: None,
            category: None,
        }
    }

    /// The refusal of a manifest that declares the forbidden `category`.
    pub fn forbidden_permission(category: &str) -> Self {
        Self {
            kind: Self::FORBIDDEN_PERMISSION.to_owned(),
            path: None,
            category: Some(category.to_owned()),
        }
    }
}

impl BundleRejection {
    /// The refusal of a `backend` whose `world` this host does not run; `path` names the version.
    pub fn backend_world_unsupported(world: &str) -> Self {
        Self {
            kind: Self::BACKEND_WORLD_UNSUPPORTED.to_owned(),
            path: Some(world.to_owned()),
            category: None,
        }
    }

    /// The refusal of a `backend` component that is not a valid component of the interface;
    /// `path` is the component's path in the bundle.
    pub fn backend_component_invalid(component: &str) -> Self {
        Self {
            kind: Self::BACKEND_COMPONENT_INVALID.to_owned(),
            path: Some(component.to_owned()),
            category: None,
        }
    }
}

impl BundleRejection {
    /// The refusal of a `backend` request outside what haex-vault gives; `path` names the key.
    pub fn backend_resources_out_of_range(key: &str) -> Self {
        Self {
            kind: Self::BACKEND_RESOURCES_OUT_OF_RANGE.to_owned(),
            path: Some(key.to_owned()),
            category: None,
        }
    }
}

impl From<haex_bundle::BundleError> for BundleRejection {
    fn from(error: haex_bundle::BundleError) -> Self {
        // The technical message stays in the log; the dialog names the kind (and the path).
        log::info!("extension bundle refused: {error}");
        Self {
            kind: error.kind.as_str().to_owned(),
            path: error.path,
            category: None,
        }
    }
}

impl From<BundleRejection> for HaexError {
    fn from(rejection: BundleRejection) -> Self {
        HaexError::ExtensionInstall {
            reason: rejection.kind,
        }
    }
}

/// Verifies a `.xt` archive with every rule of the format.
pub fn verify_bundle(bytes: &[u8]) -> Result<VerifiedBundle, BundleRejection> {
    Ok(haex_bundle::verify_archive(bytes)?)
}

/// Lower-case hex of the SHA-256 of the signed message, the input of
/// [`crate::extensions::ids::bundle_id`].
pub fn signed_message_hex(bundle: &VerifiedBundle) -> String {
    crate::sync::keys::hex(&bundle.signed_message_sha256)
}
