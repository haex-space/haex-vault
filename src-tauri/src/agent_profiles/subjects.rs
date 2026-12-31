//! Who profiles apply to, as the pages list them (spec 083 FR-016, data-model.md "Member count"):
//! the agents of every device of the vault (`haex_mcp_agents` is synced), the providers and their
//! models. The profile of each is what `resolve::profile_of` says, so the page and the rights agree.
//! The member count of a profile is derived from this list, so the number a page shows and the
//! agents it lists are the same; every subject without a row is a member of "Standard".

use std::collections::{HashMap, HashSet};

use haex_crdt::rusqlite::params;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use super::choices::ProfileChoice;
use super::{resolve, store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::registry::{AgentKind, AgentStatus};
use crate::storage::known_devices;
use crate::storage::models;
use crate::storage::providers::{self, Provider, ProviderCapability, ProviderKind};
use crate::storage::query::Query;

/// What kind of agent a subject is, as the pages label it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum SubjectKind {
    /// "Externer Agent".
    External,
    /// "Lokaler Agent": a model of the chat agent, of a local, an API or an Abo-Agent's provider
    /// alike (spec 083 FR-027).
    Builtin,
    /// "Anbieter": a provider of models, a member of profiles for every model it has (PR M).
    Provider,
}

/// One subject with the profile it is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct AgentSubjectView {
    /// `agent:<id>` or `provider:<id>` for a membership command; a model is listed with its
    /// provider's profile.
    pub subject: String,
    pub kind: SubjectKind,
    pub name: String,
    /// The alias of the device an agent is registered on; absent for a model.
    pub device: Option<String>,
    /// The profile that applies to the subject now: its own, a model's that of its provider
    /// (spec 083 FR-006, FR-034); "Standard" when it has none.
    pub profile_id: String,
    pub profile_name: String,
    /// The profile the subject is a member of: none or one; "Standard", which every subject is in
    /// without a row, is not among them. A model has none, it follows its provider.
    pub profiles: Vec<ProfileChoice>,
    /// Present for registered agents.
    pub status: Option<AgentStatus>,
    /// A model that is assigned but not offered any more, or a provider whose record disappeared.
    pub missing: bool,
    /// A model of the local provider: downloaded or imported on a device of the vault. The page
    /// lists these as rows, the models of the provider APIs in a pick list.
    pub local: bool,
    /// The name of the provider whose API or subscription answers a model; the page groups the
    /// models by it. Absent for an agent, a local model and a model that is gone.
    pub provider: Option<String>,
    /// `provider:<id>` of the provider a model belongs to: the profile of that subject is the
    /// model's too (FR-034).
    pub provider_subject: Option<String>,
}

/// A profile with the number of subjects in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct AgentProfileView {
    pub id: String,
    pub name: String,
    pub is_standard: bool,
    pub member_count: u32,
}

/// Every profile, "Standard" first, then by name, each with its member count.
pub fn profile_views(q: &mut impl Query) -> haex_crdt::Result<Vec<AgentProfileView>> {
    let subjects = list_subjects(q)?;
    let mut counts: HashMap<String, u32> = HashMap::new();
    // A provider is no subject to count: its models are, through it.
    for subject in subjects.iter().filter(|s| s.kind != SubjectKind::Provider) {
        *counts.entry(subject.profile_id.clone()).or_default() += 1;
    }
    let count_of = |id: &Uuid| counts.get(&id.to_string()).copied().unwrap_or(0);
    let mut views = vec![AgentProfileView {
        id: STANDARD_PROFILE_ID.to_string(),
        name: store::STANDARD_NAME.to_owned(),
        is_standard: true,
        member_count: count_of(&STANDARD_PROFILE_ID),
    }];
    for profile in store::profiles(q)? {
        if profile.id == STANDARD_PROFILE_ID {
            continue;
        }
        views.push(AgentProfileView {
            id: profile.id.to_string(),
            member_count: count_of(&profile.id),
            name: profile.name,
            is_standard: false,
        });
    }
    Ok(views)
}

/// The profile of `subject` as the resolver decides it, with the membership list a page shows.
fn profile_of(
    q: &mut impl Query,
    subject: &Subject,
) -> haex_crdt::Result<(String, String, Vec<ProfileChoice>)> {
    let (id, name) = resolve::profile_of(q, subject)?;
    let own = if id == STANDARD_PROFILE_ID || matches!(subject, Subject::Model(_)) {
        Vec::new()
    } else {
        vec![ProfileChoice {
            id: id.to_string(),
            name: name.clone(),
        }]
    };
    Ok((id.to_string(), name, own))
}

/// Every subject of the vault with the profile that applies to it now: the external agents of every
/// device (a blocked one has no rights and is left out), the models, then the providers.
pub fn list_subjects(q: &mut impl Query) -> haex_crdt::Result<Vec<AgentSubjectView>> {
    let devices: HashMap<Uuid, Option<String>> = known_devices::list_devices(q)?
        .into_iter()
        .map(|device| (device.vault_device_uuid, device.alias))
        .collect();
    let rows = q.query_map(
        "SELECT id, vault_device_uuid, kind, client_name, status FROM haex_mcp_agents \
         ORDER BY registered_at DESC",
        params![],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    )?;
    let mut subjects = Vec::new();
    for (id, device, kind, name, status) in rows {
        let (Ok(id), Ok(device), Some(kind), Some(status)) = (
            Uuid::parse_str(&id),
            Uuid::parse_str(&device),
            AgentKind::parse(&kind),
            AgentStatus::parse(&status),
        ) else {
            continue;
        };
        if status == AgentStatus::Blocked {
            continue;
        }
        // A delegate's row is a technical identity; its models are the subjects (FR-027).
        if kind != AgentKind::External {
            continue;
        }
        let subject = Subject::Agent(id);
        let (profile_id, profile_name, profiles) = profile_of(q, &subject)?;
        subjects.push(AgentSubjectView {
            subject: subject.key(),
            kind: SubjectKind::External,
            name,
            device: devices.get(&device).cloned().flatten(),
            profile_id,
            profile_name,
            profiles,
            status: Some(status),
            missing: false,
            local: false,
            provider: None,
            provider_subject: None,
        });
    }
    // The models of the local agent (spec 083 FR-008): every model of the local provider (its row
    // exists once a file of it was downloaded or imported on any device of the vault, whatever its
    // state on this one: the user may switch between several) and the chat models of the vault's API
    // providers. A model has no membership; the profile is its provider's (FR-034).
    // Under the names a sync cannot make equal (spec 128 FR-010), as the provider list shows them.
    let mut rows = providers::list_providers(q)?;
    crate::providers::account_names::resolve(&mut rows);
    let providers: HashMap<Uuid, Provider> = rows
        .into_iter()
        .map(|provider| (provider.id, provider))
        .collect();
    let mut provider_ids: HashSet<Uuid> = providers
        .values()
        .filter(|provider| provider.capability == ProviderCapability::Chat)
        .map(|provider| provider.id)
        .collect();
    // A provider whose record or last model has disappeared stays listed while it has a membership,
    // so the user can still move it.
    for key in q.query_map(
        "SELECT DISTINCT subject FROM haex_agent_profile_members WHERE subject LIKE 'provider:%'",
        params![],
        |row| row.get::<_, String>(0),
    )? {
        if let Some(Subject::Provider(id)) = Subject::parse(&key) {
            provider_ids.insert(id);
        }
    }
    let mut of_provider: HashMap<Uuid, (String, String, Vec<ProfileChoice>)> = HashMap::new();
    let mut models_listed: Vec<AgentSubjectView> = Vec::new();
    for model in models::list_all_models(q)? {
        // A model whose provider row is not here (yet) but whose file was installed is a local one.
        let provider = providers.get(&model.provider_id);
        let kind = match provider {
            Some(provider) => provider.kind,
            None if model.file_sha256.is_some() => ProviderKind::Local,
            None => continue,
        };
        if provider.is_some_and(|provider| provider.capability != ProviderCapability::Chat) {
            continue;
        }
        provider_ids.insert(model.provider_id);
        let name = match (kind, provider) {
            (ProviderKind::ApiKey | ProviderKind::CliDelegate, Some(provider)) => {
                format!("{} ({})", model.name, provider.shown_name())
            }
            _ => model.name.clone(),
        };
        if let std::collections::hash_map::Entry::Vacant(entry) =
            of_provider.entry(model.provider_id)
        {
            let own = profile_of(q, &Subject::Provider(model.provider_id))?;
            entry.insert(own);
        }
        let (profile_id, profile_name, _) = &of_provider[&model.provider_id];
        models_listed.push(AgentSubjectView {
            subject: Subject::Model(model.id.clone()).key(),
            kind: SubjectKind::Builtin,
            name,
            device: None,
            profile_id: profile_id.clone(),
            profile_name: profile_name.clone(),
            profiles: Vec::new(),
            status: None,
            missing: false,
            local: kind == ProviderKind::Local,
            provider: match (kind, provider) {
                (ProviderKind::ApiKey | ProviderKind::CliDelegate, Some(provider)) => {
                    Some(provider.shown_name().to_owned())
                }
                _ => None,
            },
            provider_subject: Some(Subject::Provider(model.provider_id).key()),
        });
    }
    models_listed.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.subject.cmp(&b.subject))
    });
    subjects.extend(models_listed);
    let mut provider_ids: Vec<Uuid> = provider_ids.into_iter().collect();
    provider_ids.sort_by_key(|id| {
        providers
            .get(id)
            .map(|provider| provider.shown_name().to_lowercase())
            .unwrap_or_else(|| id.to_string())
    });
    for id in provider_ids {
        let subject = Subject::Provider(id);
        let (profile_id, profile_name, profiles) = match of_provider.remove(&id) {
            Some(own) => own,
            None => profile_of(q, &subject)?,
        };
        let provider = providers.get(&id);
        subjects.push(AgentSubjectView {
            subject: subject.key(),
            kind: SubjectKind::Provider,
            name: provider
                .map(|provider| provider.shown_name().to_owned())
                .unwrap_or_else(|| id.to_string()),
            device: None,
            profile_id,
            profile_name,
            profiles,
            status: None,
            missing: provider.is_none(),
            local: provider.is_some_and(|provider| provider.kind == ProviderKind::Local),
            provider: None,
            provider_subject: None,
        });
    }
    Ok(subjects)
}
