//! The questions to the user (spec 021): the registration dialog (US1, FR-006, FR-009, FR-011) and
//! the call prompt (US3, FR-021 to FR-023). An unknown agent that connects asks haex-vault's window, and
//! the answer carries its agent profile and approval mode; at most one dialog per slug and three in all
//! may be open, a further unknown agent is turned away without a dialog. A call asks when the
//! agent's approval mode says so. Both park on `prompt_park.rs` for five minutes.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use super::grants::Rights;
use super::registry::{AgentMode, Transport};
use crate::agent_profiles::choices::ProfileChoice;
use crate::chat::tools::action_tool::{ActionEffect, ActionTitles, AgentActionDef};
use crate::chat::tools::permission::{decide, decide_for_tool, Decision};
use crate::chat::tools::RiskClass;
use crate::consent::{Asker, Consent, ConsentKind, Effect, Facts, Lasts, Missing, Parked, Yes};
use crate::locks::lock_or_recover;
use crate::prompt_park::PromptPark;

/// How long a registration dialog waits (data-model.md, "Registrierungsdialog").
pub const REGISTRATION_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How many registration dialogs may be open at once (FR-011).
pub const MAX_OPEN_REGISTRATIONS: usize = 3;

/// Event a registration question goes out on (contracts/tauri-commands.md).
pub const EVENT_REGISTRATION_REQUEST: &str = "mcp-registration-request";
/// Event a call prompt goes out on.
pub const EVENT_CALL_REQUEST: &str = "mcp-call-request";
/// Event that closes a dialog nobody waits for any more.
pub const EVENT_PROMPT_CLOSED: &str = "mcp-prompt-closed";
/// Event the settings reload on.
pub const EVENT_AGENTS_CHANGED: &str = "mcp-agents-changed";

/// What the dialog shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RegistrationQuestion {
    pub slug: String,
    /// The agent's own claim (`clientInfo.name`), never checked.
    pub client_name: String,
    pub client_version: Option<String>,
    pub transport: Transport,
    /// What the preselected agent profile gives (spec 083), for the dialog to show read only.
    pub rights: Rights,
    /// The agent profiles to pick from, "Standard" first.
    pub profiles: Vec<ProfileChoice>,
    /// The preselected profile: "Standard", or the one an expired agent had.
    pub profile_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum RegistrationDecision {
    Register,
    Deny,
}

/// The window's answer (`mcp_registration_answer`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RegistrationAnswer {
    pub decision: RegistrationDecision,
    /// For a denial: block the agent until the user lifts it.
    #[serde(default)]
    pub remember: bool,
    /// The agent profile the agent is in from now on (spec 083); "Standard" writes no assignment.
    #[ts(type = "string")]
    pub profile_id: Uuid,
}

/// The payload of [`EVENT_REGISTRATION_REQUEST`].
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RegistrationPromptEvent {
    pub request_id: String,
    /// Unix milliseconds.
    pub expires_at: i64,
    pub question: RegistrationQuestion,
}

/// Why a dialog closed without the window answering it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum PromptClosedReason {
    Answered,
    Timeout,
    Cancelled,
}

/// The payload of [`EVENT_PROMPT_CLOSED`].
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct PromptClosed {
    pub request_id: String,
    pub reason: PromptClosedReason,
}

impl Parked<RegistrationAnswer> for RegistrationQuestion {
    fn consent(&self) -> Option<Consent<RegistrationAnswer>> {
        let profile = Uuid::parse_str(&self.profile_id);
        let answer = |decision, profile_id| RegistrationAnswer {
            decision,
            remember: false,
            profile_id,
        };
        let chosen = self
            .profiles
            .iter()
            .find(|choice| choice.id == self.profile_id);
        Some(Consent {
            facts: Facts {
                target: chosen.map(|choice| choice.name.clone()),
                // What the agent reads or deletes with its profile's rights stays so.
                ..Facts::new(
                    ConsentKind::AgentRegistration,
                    Asker::Claimed(self.client_name.clone()),
                    Lasts::Always,
                    Effect::ForGood,
                )
            },
            yes: match &profile {
                Ok(id) => Yes::Answer(answer(RegistrationDecision::Register, *id)),
                Err(_) => Yes::Needs(Missing::Choice),
            },
            no: answer(RegistrationDecision::Deny, profile.unwrap_or_default()),
        })
    }
}

pub type RegistrationPrompts = PromptPark<RegistrationQuestion, RegistrationAnswer>;

pub fn new_registration_prompts() -> RegistrationPrompts {
    PromptPark::new(REGISTRATION_TIMEOUT)
}

/// How long a call prompt waits (FR-023).
pub const CALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// The scope whose actions hand out a secret; they ask in every approval mode (FR-021).
pub const SECRET_SCOPE: &str = "passwords.secret";

/// Whether a call runs, asks first, or is refused (FR-021): the approval mode of the agent decides
/// as for the built-in agent (ADR-0006), and a secret always asks.
pub fn call_gate(mode: AgentMode, def: &AgentActionDef, confirms_itself: bool) -> Decision {
    if def.scope == SECRET_SCOPE {
        return Decision::Ask;
    }
    // An action that asks the user itself (`confirmsItself`) is not asked about twice; Plan still
    // refuses it unless it only reads (spec 065 research R8).
    decide_for_tool(
        mode.permission_mode(),
        def.effect.risk_class(),
        confirms_itself,
    )
}

/// Whether a call of an extension's tool runs, asks first, or is refused (FR-018): the approval
/// mode of the agent decides by the tool's effect, and a tool the user set to "ask" in the
/// extension asks in every mode; the stricter of the two wins, so Plan still refuses a changing
/// tool.
pub fn extension_gate(mode: AgentMode, risk: RiskClass, always_ask: bool) -> Decision {
    match (decide(mode.permission_mode(), risk), always_ask) {
        (Decision::Deny, _) => Decision::Deny,
        (_, true) => Decision::Ask,
        (decision, false) => decision,
    }
}

/// The localized names of an action, for the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct CallTitles {
    pub de: String,
    pub en: String,
}

impl From<&ActionTitles> for CallTitles {
    fn from(titles: &ActionTitles) -> Self {
        Self {
            de: titles.de.clone(),
            en: titles.en.clone(),
        }
    }
}

/// What a call prompt shows (FR-022).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct CallQuestion {
    pub agent_id: String,
    /// The agent's own claim, never checked.
    pub client_name: String,
    pub action_id: String,
    pub titles: CallTitles,
    pub effect: CallEffect,
    pub target: Option<String>,
    /// The inputs without secrets (`redact.rs`).
    #[ts(type = "Record<string, unknown>")]
    pub input: serde_json::Value,
    /// The answer hands a secret to the agent and its provider.
    pub secret: bool,
    /// A delegate's call: the chat thread that shows the prompt instead of the dialog (US6, R6).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delegate_thread_id: Option<String>,
    /// A write of the memory (spec 097 FR-021): the page as stored when the question was asked,
    /// `null` for a new page. The window shows it rather than what the agent says it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "{ description: string, body: string } | null")]
    pub memory_page: Option<serde_json::Value>,
}

/// The effect of the called action, as the prompt names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum CallEffect {
    Read,
    Write,
    Destructive,
}

impl From<ActionEffect> for CallEffect {
    fn from(effect: ActionEffect) -> Self {
        match effect {
            ActionEffect::Read => Self::Read,
            ActionEffect::Write => Self::Write,
            ActionEffect::Destructive => Self::Destructive,
        }
    }
}

/// The window's answer to a call prompt (`mcp_call_answer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum CallDecision {
    Allow,
    Deny,
}

/// The payload of [`EVENT_CALL_REQUEST`].
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct CallPromptEvent {
    pub request_id: String,
    /// Unix milliseconds.
    pub expires_at: i64,
    pub question: CallQuestion,
}

impl Parked<CallDecision> for CallQuestion {
    fn consent(&self) -> Option<Consent<CallDecision>> {
        let kind = if self.memory_page.is_some() {
            ConsentKind::MemoryWrite
        } else {
            ConsentKind::AgentCall
        };
        // A secret the agent has seen stays seen.
        let effect = if self.secret || self.effect == CallEffect::Destructive {
            Effect::ForGood
        } else {
            Effect::Reversible
        };
        let asker = Asker::Claimed(self.client_name.clone());
        Some(Consent {
            facts: Facts {
                action: Some(self.action_id.clone()),
                target: self.target.clone(),
                ..Facts::new(kind, asker, Lasts::Once, effect)
            },
            yes: Yes::Answer(CallDecision::Allow),
            no: CallDecision::Deny,
        })
    }
}

pub type CallPrompts = PromptPark<CallQuestion, CallDecision>;

pub fn new_call_prompts() -> CallPrompts {
    PromptPark::new(CALL_TIMEOUT)
}

/// Keeps the count of open registration dialogs (FR-011). Cheap to clone.
#[derive(Clone, Default)]
pub struct RegistrationGate {
    open: Arc<Mutex<HashSet<String>>>,
}

/// One open slot; dropping it frees the slot.
pub struct GateTicket {
    gate: RegistrationGate,
    slug: String,
}

impl RegistrationGate {
    /// A slot for `slug`, or `None` when one is open for it or all are taken.
    pub fn try_open(&self, slug: &str) -> Option<GateTicket> {
        let mut open = lock_or_recover(&self.open);
        if open.len() >= MAX_OPEN_REGISTRATIONS || open.contains(slug) {
            return None;
        }
        open.insert(slug.to_owned());
        Some(GateTicket {
            gate: self.clone(),
            slug: slug.to_owned(),
        })
    }

    pub fn open_count(&self) -> usize {
        lock_or_recover(&self.open).len()
    }
}

impl Drop for GateTicket {
    fn drop(&mut self) {
        lock_or_recover(&self.gate.open).remove(&self.slug);
    }
}
