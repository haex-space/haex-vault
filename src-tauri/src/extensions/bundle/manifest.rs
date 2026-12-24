//! The typed view of a verified manifest (data-model.md §Rust-Typen).
//!
//! The manifest is valid once `haex-bundle` accepted the bundle; this view only reads the fields
//! haex-vault uses. Optional fields of the wrong type count as absent, never as an error: the format
//! does not constrain them, so the tool would sign them.

use std::collections::BTreeMap;

use haex_bundle::jcs::JsonValue;

use super::{BundleRejection, VerifiedBundle};
use crate::chat::tools::action_tool::schema_in_subset;
use crate::extensions::ids::{ExtensionName, PublicKey};
use crate::extensions::permissions::manifest_map::{
    map_manifest_permissions, map_manifest_tools, DeclaredPermissions,
};

const DEFAULT_ENTRY: &str = "index.html";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: ExtensionName,
    pub version: semver::Version,
    pub public_key: PublicKey,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    /// Path of the icon inside the bundle.
    pub icon: Option<String>,
    /// Path of the entry page inside the bundle.
    pub entry: String,
    pub single_instance: bool,
    pub migrations_dir: Option<String>,
    /// Translations of name and description per locale, as the manifest writes them.
    pub i18n: Option<serde_json::Value>,
    pub permissions: DeclaredPermissions,
    /// Tools the extension offers to the agent (spec 018), in manifest order.
    pub tools: Vec<ManifestTool>,
    /// Kinds of link the extension opens (spec 063), as the manifest writes them. A kind haex-vault
    /// does not know stays here; [`Manifest::opens`] only answers for the known ones.
    pub openers: Vec<String>,
    /// The WebAssembly backend the extension ships (spec 110); `None` when it has none.
    pub backend: Option<BackendDecl>,
    /// The extension's device-local tables its author declares safe to delete
    /// (`localData.clearable`, spec 112 R6), lower case, as the extension names them without the
    /// prefix. Empty when the manifest declares none or the field has another shape.
    pub local_data_clearable: Vec<String>,
    /// The suites the extension delivers to the device self-test (`selftest.suites`, spec 111
    /// `contracts/test-extension.md`), in manifest order. Empty when the manifest declares none or
    /// the block has another shape.
    pub selftest_suites: Vec<SelftestSuite>,
}

/// A suite an extension delivers to the self-test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelftestSuite {
    /// Lower case letters, digits and `-`, at most [`MAX_SUITE_ID`] characters.
    pub id: String,
    /// The readable name, at most [`MAX_SUITE_NAME`] characters.
    pub name: String,
}

const MAX_SUITE_ID: usize = 64;
const MAX_SUITE_NAME: usize = 256;

/// The `backend` block of the manifest (spec 110, `contracts/manifest-backend.md`). `haex-bundle`
/// checked its shape; whether the component is valid and fits the world is checked when it is
/// installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendDecl {
    /// Path of the component inside the bundle.
    pub component: String,
    /// The interface version, `haex:<name>@<major>.<minor>.<patch>`.
    pub world: String,
    pub resources: BackendResources,
}

/// What the extension would like (spec 110, phase 2 shows and confirms it); in phase 1 it is
/// only read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackendResources {
    pub wall_clock_ms: Option<u64>,
    pub memory_mib: Option<u64>,
    pub fuel: Option<u64>,
}

/// A kind of link haex-vault can hand to an extension (spec 063 `contracts/manifest-openers.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenerKind {
    /// Write an e-mail: `mailto:` links and the mail button.
    MailCompose,
}

impl OpenerKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "mail.compose" => Some(Self::MailCompose),
            _ => None,
        }
    }
}

/// What a tool does (spec 018, Clarification 2026-10-10); it sets how the agent's calls are
/// approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolEffect {
    Read,
    Change,
    Destructive,
}

/// A tool of the manifest's `tools` block (`contracts/manifest-tools.md`). The format is checked
/// by `haex-bundle`; whether haex-vault can check the input is `supported`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestTool {
    pub name: String,
    pub title_de: String,
    pub title_en: String,
    /// For the model, in English.
    pub description: String,
    pub input_schema: serde_json::Value,
    pub effect: ToolEffect,
    pub examples_de: Vec<String>,
    pub examples_en: Vec<String>,
    /// The input schema keeps to the subset haex-vault validates (research R5); a tool outside it is
    /// installed but never offered.
    pub supported: bool,
}

#[derive(serde::Deserialize)]
struct Localized<T> {
    de: T,
    en: T,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTool {
    name: String,
    title: Localized<String>,
    description: String,
    input_schema: serde_json::Value,
    effect: ToolEffect,
    examples: Localized<Vec<String>>,
}

/// The `tools` block, already checked by `haex-bundle`; absent or `null` means none.
fn tools(manifest: &BTreeMap<String, JsonValue>) -> Option<Vec<ManifestTool>> {
    let Some(tools) = manifest.get("tools").filter(|v| !v.is_null()) else {
        return Some(Vec::new());
    };
    let raw: Vec<RawTool> = serde_json::from_value(serde_json::Value::from(tools)).ok()?;
    Some(
        raw.into_iter()
            .map(|tool| ManifestTool {
                supported: schema_in_subset(&tool.input_schema),
                name: tool.name,
                title_de: tool.title.de,
                title_en: tool.title.en,
                description: tool.description,
                input_schema: tool.input_schema,
                effect: tool.effect,
                examples_de: tool.examples.de,
                examples_en: tool.examples.en,
            })
            .collect(),
    )
}

/// The `openers` block: only an array of strings counts, anything else is read as none.
fn openers(manifest: &BTreeMap<String, JsonValue>) -> Vec<String> {
    let Some(serde_json::Value::Array(entries)) =
        manifest.get("openers").map(serde_json::Value::from)
    else {
        return Vec::new();
    };
    entries
        .into_iter()
        .map(|entry| entry.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// `localData.clearable`: a list of table names. Anything else, or a list with an entry that is not
/// a string, declares nothing: a declaration lets data be deleted, so a doubtful one counts as none.
fn local_data_clearable(manifest: &BTreeMap<String, JsonValue>) -> Vec<String> {
    let Some(serde_json::Value::Array(entries)) = manifest
        .get("localData")
        .map(serde_json::Value::from)
        .and_then(|block| block.get("clearable").cloned())
    else {
        return Vec::new();
    };
    entries
        .into_iter()
        .map(|entry| entry.as_str().map(str::to_ascii_lowercase))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// `selftest.suites`: a list of `{ id, name }`. Anything else, or a list with one doubtful entry (a
/// wrong shape, an id outside its rule, a name that is empty or too long, an id used twice), delivers
/// nothing: the id names the results and the call, so a doubtful list is not run.
fn selftest_suites(manifest: &BTreeMap<String, JsonValue>) -> Vec<SelftestSuite> {
    let Some(serde_json::Value::Array(entries)) = manifest
        .get("selftest")
        .map(serde_json::Value::from)
        .and_then(|block| block.get("suites").cloned())
    else {
        return Vec::new();
    };
    let suite = |entry: &serde_json::Value| {
        let id = entry.get("id")?.as_str()?;
        let name = entry.get("name")?.as_str()?;
        let id_ok = !id.is_empty()
            && id.len() <= MAX_SUITE_ID
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let name_ok = !name.is_empty() && name.chars().count() <= MAX_SUITE_NAME;
        (id_ok && name_ok).then(|| SelftestSuite {
            id: id.to_owned(),
            name: name.to_owned(),
        })
    };
    let suites: Option<Vec<SelftestSuite>> = entries.iter().map(suite).collect();
    match suites {
        Some(suites)
            if suites
                .iter()
                .enumerate()
                .all(|(i, s)| suites[..i].iter().all(|earlier| earlier.id != s.id)) =>
        {
            suites
        }
        _ => Vec::new(),
    }
}

/// The `backend` block: an object with a string `component` and `world` counts, anything else is
/// read as none (the format refused a bad block when the bundle was verified).
fn backend(manifest: &BTreeMap<String, JsonValue>) -> Option<BackendDecl> {
    let serde_json::Value::Object(block) = manifest.get("backend").map(serde_json::Value::from)?
    else {
        return None;
    };
    let component = block.get("component")?.as_str()?.to_owned();
    let world = block.get("world")?.as_str()?.to_owned();
    let resource = |key: &str| {
        block
            .get("resources")
            .and_then(|resources| resources.get(key))
            .and_then(serde_json::Value::as_u64)
    };
    Some(BackendDecl {
        component,
        world,
        resources: BackendResources {
            wall_clock_ms: resource("wallClockMs"),
            memory_mib: resource("memoryMiB"),
            fuel: resource("fuel"),
        },
    })
}

fn text(manifest: &BTreeMap<String, JsonValue>, key: &str) -> Option<String> {
    manifest
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl Manifest {
    /// Reads the manifest of a bundle that `haex-bundle` verified. `displayMode` is accepted and
    /// ignored: an extension always opens as a tab (FR-014).
    pub fn from_verified(bundle: &VerifiedBundle) -> Result<Self, BundleRejection> {
        Self::from_object(&bundle.manifest)?.allowed()
    }

    /// Refuses a manifest that declares a permission no manifest may carry (spec 048 FR-037), at
    /// install, update and when a development version loads. A stored manifest is read without
    /// this check: it was checked when it was installed.
    fn allowed(self) -> Result<Self, BundleRejection> {
        match self.permissions.forbidden_categories.first() {
            Some(category) => Err(BundleRejection::forbidden_permission(category)),
            None => Ok(self),
        }
    }

    /// Reads `haextension/manifest.json` of a project loaded in developer mode (US12): restricted
    /// JSON, not necessarily canonical, and unsigned; the same fields and rules otherwise.
    ///
    /// The project's `package.json` fills in as the SDK's `readManifest` does when it builds the
    /// extension: its `name` always wins (the SDK names the tables with it, and `haex init` writes
    /// no name into the manifest), `version`, `author` and `homepage` count where the manifest has
    /// none. A `package.json` that is missing or no JSON object adds nothing, as in the SDK.
    pub fn from_dev_file(
        manifest_json: &str,
        package_json: Option<&str>,
    ) -> Result<Self, BundleRejection> {
        let Ok(JsonValue::Object(mut manifest)) = haex_bundle::jcs::parse_restricted(manifest_json)
        else {
            return Err(BundleRejection::new(
                haex_bundle::ErrorKind::ManifestInvalid,
            ));
        };
        let package = package_json
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
            .unwrap_or_default();
        let from_package = |key: &str| {
            package
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(|value| JsonValue::String(value.to_owned()))
        };
        // A bundle's tools and openers are checked by `haex-bundle` on verification; a development
        // version is never verified, so its blocks get the same checks here.
        if let Some(tools) = manifest.get("tools").filter(|v| !v.is_null()) {
            haex_bundle::tools::check_tools(tools)
                .map_err(|_| BundleRejection::new(haex_bundle::ErrorKind::ManifestInvalid))?;
        }
        if let Some(openers) = manifest.get("openers").filter(|v| !v.is_null()) {
            haex_bundle::openers::check_openers(openers)
                .map_err(|_| BundleRejection::new(haex_bundle::ErrorKind::ManifestInvalid))?;
        }
        if let Some(backend) = manifest.get("backend") {
            let component = backend
                .as_object()
                .and_then(|block| block.get("component"))
                .and_then(JsonValue::as_str)
                .ok_or_else(|| BundleRejection::new(haex_bundle::ErrorKind::ManifestInvalid))?;
            // A dev manifest has no signed-file list; provide the declared path so the format
            // crate applies the same strict shape, path, world, and resource rules as a bundle.
            let files = [haex_bundle::SignedFile {
                path: component.to_owned(),
                sha256: String::new(),
                size: 0,
            }];
            haex_bundle::backend::check_backend(backend, &files)
                .map_err(|_| BundleRejection::new(haex_bundle::ErrorKind::ManifestInvalid))?;
        }
        if let Some(name) = from_package("name") {
            manifest.insert("name".to_owned(), name);
        }
        for key in ["version", "author", "homepage"] {
            if matches!(manifest.get(key), None | Some(JsonValue::Null)) {
                if let Some(value) = from_package(key) {
                    manifest.insert(key.to_owned(), value);
                }
            }
        }
        Self::from_object(&manifest)?.allowed()
    }

    /// Reads the stored `manifest_json` of a bundle that was verified when it was installed.
    pub fn from_stored(manifest_json: &[u8]) -> Result<Self, BundleRejection> {
        match haex_bundle::jcs::parse_canonical(manifest_json) {
            Ok(JsonValue::Object(manifest)) => Self::from_object(&manifest),
            _ => Err(BundleRejection::new(
                haex_bundle::ErrorKind::ManifestNotCanonical,
            )),
        }
    }

    /// Reads manifest fields and maps declared permissions and tools; invalid required fields
    /// or malformed tools return `ManifestInvalid`.
    fn from_object(manifest: &BTreeMap<String, JsonValue>) -> Result<Self, BundleRejection> {
        let invalid = || BundleRejection::new(haex_bundle::ErrorKind::ManifestInvalid);
        let name = text(manifest, "name")
            .and_then(|n| ExtensionName::parse(&n).ok())
            .ok_or_else(invalid)?;
        let version = text(manifest, "version")
            .and_then(|v| semver::Version::parse(&v).ok())
            .ok_or_else(invalid)?;
        let public_key = text(manifest, "publicKey")
            .and_then(|k| PublicKey::parse(&k).ok())
            .ok_or_else(invalid)?;
        let permissions = manifest
            .get("permissions")
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null);
        let tools = tools(manifest).ok_or_else(invalid)?;
        let mut permissions = map_manifest_permissions(&permissions);
        permissions.declared.extend(map_manifest_tools(&tools));
        Ok(Self {
            name,
            version,
            public_key,
            display_name: text(manifest, "displayName"),
            description: text(manifest, "description"),
            author: text(manifest, "author"),
            homepage: text(manifest, "homepage"),
            icon: text(manifest, "icon"),
            entry: text(manifest, "entry").unwrap_or_else(|| DEFAULT_ENTRY.to_owned()),
            single_instance: matches!(manifest.get("singleInstance"), Some(JsonValue::Bool(true))),
            migrations_dir: text(manifest, "migrationsDir"),
            i18n: manifest
                .get("i18n")
                .filter(|v| v.as_object().is_some())
                .map(serde_json::Value::from),
            permissions,
            tools,
            openers: openers(manifest),
            backend: backend(manifest),
            local_data_clearable: local_data_clearable(manifest),
            selftest_suites: selftest_suites(manifest),
        })
    }

    /// The kinds in [`Manifest::openers`] that haex-vault knows, in manifest order (FR-013).
    pub fn known_openers(&self) -> Vec<String> {
        self.openers
            .iter()
            .filter(|name| OpenerKind::from_name(name).is_some())
            .cloned()
            .collect()
    }

    /// Whether the extension registered for `kind` of link (FR-011).
    pub fn opens(&self, kind: OpenerKind) -> bool {
        self.openers
            .iter()
            .any(|name| OpenerKind::from_name(name) == Some(kind))
    }

    /// The name to show: `displayName`, else `name`.
    pub fn title(&self) -> &str {
        self.display_name
            .as_deref()
            .unwrap_or_else(|| self.name.as_str())
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod manifest_tests;
