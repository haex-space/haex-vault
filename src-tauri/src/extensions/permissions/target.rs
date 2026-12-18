//! Targets of permissions and how a request matches them (contracts/permissions.md §Arten).
//!
//! Every kind has its own target form. A path matches by whole path components and a domain at a
//! label boundary, so `/a/docs` never covers `/a/docs-private` and `example.org` never covers
//! `badexample.org`. A request target is always the resolved one (a canonical path, a parsed URL);
//! resolving is the caller's job.

use std::path::{Component, Path, PathBuf};

use super::address_grant::{class_covers, parse_url_target, same_loopback_host, PortPattern};
use super::model::PermissionKind;
use crate::extensions::ids::{ExtensionName, ExtensionTable, PublicKey, TablePrefix};
use crate::net_class::AddressClass;
use crate::passwords::ids::fold;

/// The target of a stored permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// `*`: everything of this kind (not for `database`).
    Any,
    /// All tables of one extension: `<publicKey>__<name>__*`.
    ExtensionTables(TablePrefix),
    /// One table of one extension.
    ExtensionTable(ExtensionTable),
    /// A file, or a folder with everything below it.
    Path(PathBuf),
    /// `scheme://host[:port]/path[*]`.
    Url(UrlPattern),
    /// A domain without scheme: the domain itself and its subdomains, or with `*.` only the
    /// subdomains.
    Domain(HostPattern),
    /// A mail server, on one port or on all.
    MailServer { host: String, port: Option<u16> },
    /// A program, by its canonical path.
    Program(PathBuf),
    /// A tag of the password manager or a group of the address book, by name, compared in its
    /// folded form.
    Tag(String),
    /// A remote storage, by its id; for the action `add` the host of an endpoint
    /// (`host:port`, `host`, an IPv6 address as `[addr]` or `[addr]:port`), matched like a mail
    /// server (spec 038 FR-009b).
    StorageId(String),
    /// One encrypted folder: `<storage_id>/<folder_id>` (spec 048, contracts/bridge.md). Never a
    /// wildcard: a grant names exactly one folder.
    EncryptedFolder(FolderRef),
    /// An agent tool, by its manifest name (`^[a-z][a-z0-9_]{0,31}$`).
    Tool(String),
    /// A model, by its `models.id` (spec 055).
    Model(String),
    /// A provider, by its id in the canonical spelling of a UUID (spec 055).
    Provider(String),
}

/// An encrypted folder of a storage: the storage's id and the Base32 id of the folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FolderRef {
    pub storage_id: String,
    pub folder_id: String,
}

impl FolderRef {
    /// `<storage_id>/<folder_id>`: a storage id (`device:/` holds a `/` itself) and a folder id in
    /// the spelling of [`encode_id`](crate::files::encrypted::format::encode_id).
    pub fn parse(value: &str) -> Option<Self> {
        // The folder id never holds a `/`; a storage id may (`device:/`, spec 048 US7).
        let (storage_id, folder_id) = value.rsplit_once('/')?;
        let valid_storage = !storage_id.is_empty()
            && storage_id.len() <= 128
            && storage_id.chars().all(|c| !c.is_control() && c != '*');
        (valid_storage && crate::files::encrypted::format::decode_id(folder_id).is_some()).then(
            || Self {
                storage_id: storage_id.to_owned(),
                folder_id: folder_id.to_owned(),
            },
        )
    }

    /// The stored form, the inverse of [`FolderRef::parse`].
    pub fn target(&self) -> String {
        format!("{}/{}", self.storage_id, self.folder_id)
    }
}

/// How a host part of a target matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPattern {
    /// Exactly this host.
    Exact(String),
    /// Only subdomains of this domain (`*.example.org`).
    Subdomains(String),
    /// The domain and its subdomains (`example.org`).
    DomainAndSubdomains(String),
}

/// A URL pattern of a `web` permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlPattern {
    pub scheme: String,
    pub host: HostPattern,
    pub port: PortPattern,
    pub path: String,
    /// `true`: the pattern ended in `*` and matches every path starting with [`Self::path`].
    pub path_prefix: bool,
    /// The kind of address this grant is for (spec 123 R4); only a request whose address has the
    /// same class falls under it.
    pub class: AddressClass,
}

/// What a request is about, already resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestTarget {
    /// For kinds without targets (`notifications`).
    Any,
    Table(ExtensionTable),
    Path(PathBuf),
    Url(WebRequest),
    MailServer {
        host: String,
        port: u16,
    },
    Program(PathBuf),
    Tag(String),
    StorageId(String),
    /// The host of a storage endpoint an extension proposes (spec 038 FR-009b).
    Endpoint {
        host: String,
        port: u16,
    },
    EncryptedFolder(FolderRef),
    /// A model, by its `models.id`.
    Model(String),
    /// A provider, by its id.
    Provider(String),
}

/// A parsed http(s) request URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRequest {
    pub scheme: String,
    /// Lower case, without a trailing dot.
    pub host: String,
    /// `None` for the default port of the scheme.
    pub port: Option<u16>,
    pub path: String,
    /// The class of the address the host would connect to (spec 123 FR-011). A request that has
    /// not been resolved yet is public; [`Self::with_class`] sets the address's own.
    pub class: AddressClass,
    /// The scheme as the extension gave it: `ws` or `wss` for a socket, which is matched as
    /// `http` or `https`; for the dialog.
    pub given_scheme: String,
}

impl WebRequest {
    /// Parses an `http` or `https` URL; anything else is not a web request.
    pub fn parse(value: &str) -> Option<Self> {
        Self::parse_schemes(value, &["http", "https"])
    }

    /// Parses a `ws`, `wss`, `http` or `https` URL of a socket; `ws` is matched as `http` and
    /// `wss` as `https`, so one grant names both (spec 123 contracts/permissions-delta.md).
    pub fn parse_socket(value: &str) -> Option<Self> {
        Self::parse_schemes(value, &["ws", "wss", "http", "https"])
    }

    fn parse_schemes(value: &str, allowed: &[&str]) -> Option<Self> {
        let url = reqwest::Url::parse(value).ok()?;
        let given = url.scheme();
        if !allowed.contains(&given) {
            return None;
        }
        let scheme = match given {
            "ws" => "http",
            "wss" => "https",
            other => other,
        };
        Some(Self {
            scheme: scheme.to_owned(),
            host: canonical_host(url.host_str()?),
            port: url.port(),
            path: url.path().to_owned(),
            class: AddressClass::Public,
            given_scheme: given.to_owned(),
        })
    }

    /// This request for the address of class `class`.
    pub fn with_class(&self, class: AddressClass) -> Self {
        Self {
            class,
            ..self.clone()
        }
    }
}

impl Target {
    /// Parses the target of `kind`. A target the kind does not accept is absent (FR-022); a
    /// `database` target that is not an extension prefix or table is never valid.
    pub fn parse(kind: PermissionKind, value: &str) -> Option<Self> {
        use PermissionKind as K;
        match kind {
            K::Database => parse_database(value),
            K::Filesystem if value == "*" => Some(Self::Any),
            K::Filesystem => {
                let path = value.strip_suffix("/*").unwrap_or(value);
                clean_absolute(path).map(Self::Path)
            }
            K::Web if value == "*" => Some(Self::Any),
            K::Web if value.contains("://") => parse_url_target(value).map(Self::Url),
            K::Web => parse_domain(value).map(Self::Domain),
            K::Notifications => (value == "*").then_some(Self::Any),
            K::Passwords if value == "*" => Some(Self::Any),
            K::Passwords => {
                let tag = fold(value);
                (!tag.is_empty()).then_some(Self::Tag(tag))
            }
            K::RemoteStorage if value == "*" => Some(Self::Any),
            K::RemoteStorage => (!value.is_empty()).then(|| Self::StorageId(value.to_owned())),
            K::Mail if value == "*" => Some(Self::Any),
            K::Mail => parse_mail_server(value),
            K::Shell if value == "*" => Some(Self::Any),
            K::Shell => clean_absolute(value).map(Self::Program),
            K::EncryptedFolder => FolderRef::parse(value).map(Self::EncryptedFolder),
            K::Contacts if value == "*" => Some(Self::Any),
            K::Contacts => {
                let group = fold(value);
                (!group.is_empty()).then_some(Self::Tag(group))
            }
            K::AgentTool if value == "*" => Some(Self::Any),
            K::AgentTool => is_tool_name(value).then(|| Self::Tool(value.to_owned())),
            K::Model if value == "*" => Some(Self::Any),
            K::Model => is_model_id(value).then(|| Self::Model(value.to_owned())),
            K::ModelDestination => is_provider_id(value).then(|| Self::Provider(value.to_owned())),
            K::Peers => (value == "*").then_some(Self::Any),
        }
    }

    /// Whether `request` falls under this target. Targets and requests of different kinds never
    /// match.
    pub fn matches(&self, request: &RequestTarget) -> bool {
        match (self, request) {
            (Self::Any, RequestTarget::Table(_) | RequestTarget::EncryptedFolder(_)) => false,
            // `*` of `web` is every public address, never this computer or the own network.
            (Self::Any, RequestTarget::Url(url)) => url.class == AddressClass::Public,
            (Self::Any, _) => true,
            (Self::ExtensionTables(prefix), RequestTarget::Table(table)) => &table.prefix == prefix,
            (Self::ExtensionTable(own), RequestTarget::Table(table)) => own == table,
            (Self::Path(root), RequestTarget::Path(path)) => path.starts_with(root),
            (Self::Url(pattern), RequestTarget::Url(url)) => pattern.matches(url),
            (Self::Domain(host), RequestTarget::Url(url)) => {
                url.class == AddressClass::Public && host.matches(&url.host)
            }
            (
                Self::MailServer { host, port },
                RequestTarget::MailServer {
                    host: asked,
                    port: asked_port,
                },
            ) => {
                host.eq_ignore_ascii_case(&canonical_host(asked))
                    && port.is_none_or(|port| port == *asked_port)
            }
            (Self::Program(program), RequestTarget::Program(asked)) => program == asked,
            (Self::Tag(tag), RequestTarget::Tag(asked)) => *tag == fold(asked),
            (Self::StorageId(id), RequestTarget::StorageId(asked)) => id == asked,
            (Self::EncryptedFolder(own), RequestTarget::EncryptedFolder(asked)) => own == asked,
            (Self::Model(own), RequestTarget::Model(asked)) => own == asked,
            (Self::Provider(own), RequestTarget::Provider(asked)) => own == asked,
            (Self::StorageId(host), RequestTarget::Endpoint { host: asked, port }) => {
                parse_endpoint_host(host).is_some_and(|server| {
                    server.matches(&RequestTarget::MailServer {
                        host: asked.clone(),
                        port: *port,
                    })
                })
            }
            _ => false,
        }
    }
}

/// A tool name as the manifest's `tools` block allows it: `^[a-z][a-z0-9_]{0,31}$`.
fn is_tool_name(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && value.len() <= 32
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// A `models.id`: `<provider id>:<id the provider gave>` or the id of a catalog model. The id a
/// provider gives is free text, so only what cannot be shown or compared safely is refused: an
/// empty or overlong id, a control character and blanks at either end.
fn is_model_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_MODEL_ID_CHARS
        && value == value.trim()
        && !value.chars().any(char::is_control)
}

const MAX_MODEL_ID_CHARS: usize = 512;

/// A provider id as `providers.id` is written: a UUID, lower case, with hyphens. Another spelling
/// of the same UUID would be a second row for one provider.
fn is_provider_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

impl HostPattern {
    pub fn matches(&self, host: &str) -> bool {
        let host = canonical_host(host);
        let below = |domain: &str| {
            host.strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.') && rest.len() > 1)
        };
        match self {
            Self::Exact(exact) => host == *exact,
            Self::Subdomains(domain) => below(domain),
            Self::DomainAndSubdomains(domain) => host == *domain || below(domain),
        }
    }
}

impl UrlPattern {
    pub fn matches(&self, url: &WebRequest) -> bool {
        self.scheme == url.scheme
            && class_covers(self.class, url.class)
            && (self.host.matches(&url.host) || same_loopback_host(&self.host, &url.host))
            && self.port.matches(url.port)
            && if self.path_prefix {
                url.path.starts_with(&self.path)
            } else {
                url.path == self.path
            }
    }
}

/// `<publicKey>__<name>__*` or one table of an extension.
fn parse_database(value: &str) -> Option<Target> {
    if let Some(base) = value.strip_suffix("__*") {
        let (key, name) = base.split_once("__")?;
        if name.contains("__") {
            return None;
        }
        let public_key = PublicKey::parse_case_insensitive(key).ok()?;
        let name = ExtensionName::parse(&name.to_ascii_lowercase()).ok()?;
        return Some(Target::ExtensionTables(TablePrefix { public_key, name }));
    }
    ExtensionTable::parse(value)
        .ok()
        .map(Target::ExtensionTable)
}

/// An absolute path without `.` or `..` components.
fn clean_absolute(value: &str) -> Option<PathBuf> {
    let path = Path::new(value);
    let clean = path.is_absolute()
        && path
            .components()
            .all(|c| !matches!(c, Component::CurDir | Component::ParentDir));
    clean.then(|| path.to_path_buf())
}

/// A requested host as it is compared: lower case, without the trailing dot of a fully qualified
/// name, so `example.org.` (the same server) never escapes a rule for `example.org`.
fn canonical_host(host: &str) -> String {
    let host = host.to_ascii_lowercase();
    match host.strip_suffix('.') {
        Some(stripped) => stripped.to_owned(),
        None => host,
    }
}

/// A host name: lower-case letters, digits, `-` and `.`, no empty label.
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

pub(super) fn parse_host_pattern(value: &str, bare: bool) -> Option<HostPattern> {
    let value = value.to_ascii_lowercase();
    if let Some(domain) = value.strip_prefix("*.") {
        return valid_host(domain).then(|| HostPattern::Subdomains(domain.to_owned()));
    }
    if !valid_host(&value) {
        return None;
    }
    Some(if bare {
        HostPattern::DomainAndSubdomains(value)
    } else {
        HostPattern::Exact(value)
    })
}

fn parse_domain(value: &str) -> Option<HostPattern> {
    parse_host_pattern(value, true)
}

/// The host of a storage endpoint (`add`): like a mail server, or an IPv6 address in brackets
/// (`[fd00::1]`, `[fd00::1]:9000`) in the form the request names it.
fn parse_endpoint_host(value: &str) -> Option<Target> {
    let Some(rest) = value.strip_prefix('[') else {
        return parse_mail_server(value);
    };
    let (ip, port) = rest.split_once(']')?;
    let port = match port {
        "" => None,
        port => Some(port.strip_prefix(':')?.parse::<u16>().ok()?),
    };
    let ip: std::net::Ipv6Addr = ip.parse().ok()?;
    Some(Target::MailServer {
        host: format!("[{ip}]"),
        port,
    })
}

fn parse_mail_server(value: &str) -> Option<Target> {
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
        None => (value, None),
    };
    let host = host.to_ascii_lowercase();
    valid_host(&host).then_some(Target::MailServer { host, port })
}
