//! What the window and the tools share about a desktop session, in every build: the start question
//! and the way to show and stop what runs (spec 126 FR-009, FR-010).

use crate::agent_profiles::Subject;
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use ts_rs::TS;

use crate::consent::{Asker, Consent, ConsentKind, Effect, Facts, Lasts, Parked, Yes};
use crate::mcp_server::grants::Rights;
use crate::prompt_park::PromptPark;

/// Event the start question goes out on.
pub const EVENT_DESKTOP_QUESTION: &str = "desktop-session-question";
/// Event that tells the window how the desktop session stands.
pub const EVENT_DESKTOP_SESSION: &str = "desktop-session-changed";

/// The question before an agent sees the screen. It covers looking until the session ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DesktopQuestion {
    pub request_id: String,
    /// The agent's own words, shown as its claim.
    pub purpose: String,
    /// The model that gets the pictures.
    pub model: String,
    /// The account the pictures are sent through; empty for a model of this device.
    pub provider: String,
    /// Whether it runs elsewhere, so that the pictures leave this device.
    pub cloud: bool,
}

impl Parked<bool> for DesktopQuestion {
    fn consent(&self) -> Option<Consent<bool>> {
        // What a model elsewhere has seen is out of the house.
        let effect = if self.cloud {
            Effect::ForGood
        } else {
            Effect::Reversible
        };
        let mut facts = Facts::new(
            ConsentKind::DesktopSession,
            Asker::Agent(crate::files::permissions::BUILTIN_AGENT.to_owned()),
            Lasts::Session,
            effect,
        );
        facts.action = Some("desktop.session.start".to_owned());
        facts.to = vec![if self.provider.is_empty() {
            self.model.clone()
        } else {
            format!("{} ({})", self.model, self.provider)
        }];
        facts.claim = Some(self.purpose.clone());
        Some(Consent {
            facts,
            yes: Yes::Answer(true),
            no: false,
        })
    }
}

/// The parked start questions.
pub type DesktopPrompts = PromptPark<DesktopQuestion, bool>;

/// How the running session stands, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct DesktopSessionView {
    pub purpose: String,
    /// The user moved the pointer: the agent sees nothing until the user lets it go on.
    pub paused: bool,
    /// The agent's profile has no right to passwords: the password window stays covered (FR-017).
    pub hides_passwords: bool,
}

/// The sessions of this process, as far as the window reaches them.
pub trait Running: Send + Sync {
    fn view(&self) -> Option<DesktopSessionView>;
    /// Ends the session at once.
    fn stop(&self);
    /// The window said it shows the cover, and whether a tab of a covered app is open: such a tab
    /// also shows things outside the covered area (its title, dialogs, viewers).
    fn covered(&self, passwords_open: bool);
    /// Whose rights the session runs under: the model it was started with, `None` for "Standard".
    fn subject(&self) -> Option<Subject>;
    /// The rights of `of` changed: a session of theirs that they no longer allow ends (FR-015).
    fn rights_changed(&self, of: Option<&Subject>, rights: &Rights);
    /// The user lets a paused session go on.
    fn resume(&self) -> Result<(), String>;
}

/// Managed state of the window's side; `running` stays empty on a device without desktop control.
#[derive(Default)]
pub struct DesktopControls {
    pub prompts: DesktopPrompts,
    pub running: OnceLock<Arc<dyn Running>>,
}
