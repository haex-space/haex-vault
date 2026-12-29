use serde::Serialize;
use ts_rs::TS;

use super::{preview_of, DeclaredPermissionView, ExistingInstall};
use crate::error::Result;
use crate::extensions::backend;
use crate::extensions::bundle::BundleRejection;
use crate::extensions::bundle::{verify_bundle, Manifest};
use crate::extensions::registry::backend_limits::BackendRequestView;
use crate::extensions::registry::install_source::InstallOrigin;
use crate::storage::query::Query;

/// What the install dialog shows before anything is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct InstallPreview {
    /// The bundle passed every check of the format.
    pub signature_valid: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BundleRejection>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_id: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Short form of the publisher key: the first and last four groups of four hex digits.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher_fingerprint: Option<String>,
    pub declared: Vec<DeclaredPermissionView>,
    /// Manifest categories haex-vault does not offer ("wird von haex-vault nicht unterstützt").
    pub unsupported_categories: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<ExistingInstall>,
    /// A live bundle of the same version with other content is in the vault; installing replaces
    /// it and needs a confirmation.
    pub replaces_same_version: bool,
    /// Another installed extension has the same name but another publisher (US7-2).
    pub same_name_other_publisher: bool,
    /// The kinds of link it opens that haex-vault knows (spec 063 FR-014); no permission, so the
    /// dialog only says it.
    pub openers: Vec<String>,
    /// The marketplace the bundle came from; absent for a file (spec 069 FR-011).
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<InstallOrigin>,
    /// What its backend asks for (spec 129); absent without a request.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<BackendRequestView>,
}

impl InstallPreview {
    pub(crate) fn refused(error: BundleRejection) -> Self {
        Self {
            signature_valid: false,
            error: Some(error),
            extension_id: None,
            name: None,
            display_name: None,
            version: None,
            description: None,
            author: None,
            publisher_fingerprint: None,
            declared: Vec::new(),
            unsupported_categories: Vec::new(),
            existing: None,
            replaces_same_version: false,
            same_name_other_publisher: false,
            openers: Vec::new(),
            origin: None,
            backend: None,
        }
    }
}

/// Reads and verifies `bytes` and builds the preview; a refused bundle is a preview with `error`.
pub fn install_preview(q: &mut impl Query, bytes: &[u8]) -> Result<InstallPreview> {
    let bundle = match verify_bundle(bytes) {
        Ok(bundle) => bundle,
        Err(rejection) => return Ok(InstallPreview::refused(rejection)),
    };
    let manifest = match Manifest::from_verified(&bundle) {
        Ok(manifest) => manifest,
        Err(rejection) => return Ok(InstallPreview::refused(rejection)),
    };
    if let Err(rejection) = backend::install_check::check_bundle(&bundle, &manifest) {
        return Ok(InstallPreview::refused(rejection));
    }
    preview_of(q, &bundle, &manifest)
}
