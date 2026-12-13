//! Agent profiles and registrations of the MCP server tests: the rights an agent is given, and agents registered or denied with them.

//! The fixture of the MCP server tests (spec 021): a real vault, the server on a socket in a
//! temporary directory, a fake window that answers action calls and records them, the registration
//! dialogs and call prompts caught on channels, and agents that are real rmcp clients talking through the real
//! `--mcp-agent` helper. Included per binary via `#[path = "common/mcp_fixture.rs"] mod mcp_fixture;`.
#![allow(dead_code, clippy::disallowed_methods)]

use super::{wait_for_tools, Agent, Fixture};
use haex_lib::agent_profiles::{store, Subject, STANDARD_PROFILE_ID};
use haex_lib::mcp_server::grants::Rights;
use haex_lib::mcp_server::prompts::{RegistrationAnswer, RegistrationDecision};
use std::sync::Arc;
use tokio::task::JoinHandle;
use uuid::Uuid;

impl Fixture {
    /// The agent profile that gives `rights` (spec 083), made on first use and made the active one:
    /// exactly one profile is active for the vault (FR-006a), and an agent has its rights when it
    /// is a member. Agents of one test that need the same rights share the profile.
    pub async fn profile(&self, rights: Rights) -> Uuid {
        let known = self
            .profiles
            .lock()
            .expect("profiles")
            .iter()
            .find(|(known, _)| *known == rights)
            .map(|(_, id)| *id);
        let id = match known {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4();
                let stored = rights.clone();
                self.db
                    .write(move |tx| {
                        store::create_profile(tx, id, "Test")?;
                        store::set_rights(tx, id, &stored)
                    })
                    .await
                    .expect("a profile");
                self.profiles.lock().expect("profiles").push((rights, id));
                id
            }
        };
        self.db
            .write(move |tx| store::set_active(tx, id))
            .await
            .expect("active");
        id
    }

    /// Tells the running server that the agent profile tables changed, as the table feed does for
    /// every commit, a received one too: nothing feeds the channel of this fixture by itself.
    pub fn announce_profiles(&self) {
        let tables = [
            "haex_agent_profiles",
            "haex_agent_profile_grants",
            "haex_agent_profile_members",
            "preferences",
        ];
        let _ = self
            .vault_changes
            .send(Arc::new(tables.map(str::to_owned).to_vec()));
    }

    /// Puts agent `agent` into a new profile that gives `rights`, and announces it.
    pub async fn give_rights(&self, agent: Uuid, rights: Rights) {
        let profile = self.profile(rights).await;
        self.db
            .write(move |tx| store::set_agent_profile(tx, &Subject::Agent(agent), profile))
            .await
            .expect("assigned");
        self.announce_profiles();
    }

    pub fn register(&self, id: &str, profile: Uuid) {
        assert!(self.prompts.answer(
            id,
            RegistrationAnswer {
                decision: RegistrationDecision::Register,
                remember: false,
                profile_id: profile,
            }
        ));
    }

    pub fn deny(&self, id: &str, remember: bool) {
        assert!(self.prompts.answer(
            id,
            RegistrationAnswer {
                decision: RegistrationDecision::Deny,
                remember,
                profile_id: STANDARD_PROFILE_ID,
            }
        ));
    }

    /// Connects `slug`, registers it with `rights`, so reading and changing run without a prompt
    /// (an external agent runs in Auto), and returns it once it sees tools.
    pub async fn registered(&mut self, slug: &str, rights: Rights) -> (Agent, JoinHandle<i32>) {
        let profile = self.profile(rights).await;
        let (agent, helper) = self.agent(slug).await.expect("connected");
        let (id, _) = self.next_question().await;
        self.register(&id, profile);
        wait_for_tools(&agent).await;
        (agent, helper)
    }

    /// Connects `slug` and registers it in "Standard", so it has whatever "Standard" gives.
    pub async fn registered_in_standard(&mut self, slug: &str) -> (Agent, JoinHandle<i32>) {
        let (agent, helper) = self.agent(slug).await.expect("connected");
        let (id, _) = self.next_question().await;
        self.register(&id, STANDARD_PROFILE_ID);
        wait_for_tools(&agent).await;
        (agent, helper)
    }
}
