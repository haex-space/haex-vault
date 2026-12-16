//! Duplicate contacts in the service (spec 119): the overview, merging what the person chose, the
//! pairs kept apart, and the pass that runs after a sync. Only the window and haex-vault's own
//! functions merge; an agent or extension never does.

use super::{Caller, ContactsService};
use crate::contacts::access::{require_haex, require_user};
use crate::contacts::duplicates::groups::Pair;
use crate::contacts::duplicates::pass::{self, Overview};
use crate::error::Result;
use crate::passwords::clock;

impl ContactsService {
    /// The groups that merge and the pairs to ask about.
    pub async fn duplicates_overview(&self, caller: &Caller) -> Result<Overview> {
        require_user(caller)?;
        self.db()
            .read(|q| pass::overview(q).map_err(Into::into))
            .await
    }

    /// Merges the groups by their winner and the uncertain pairs the person chose; returns how many
    /// contacts merged away.
    pub async fn duplicates_merge(
        &self,
        caller: &Caller,
        groups: Vec<(String, Vec<String>)>,
        pairs: Vec<(String, String)>,
        keep_apart: Vec<(String, String)>,
    ) -> Result<usize> {
        require_user(caller)?;
        let pairs = pairs.iter().map(|(a, b)| Pair::of(a, b)).collect();
        let keep_apart = keep_apart.iter().map(|(a, b)| Pair::of(a, b)).collect();
        let merged =
            pass::merge_selected(self.db(), groups, pairs, keep_apart, &clock::now()).await?;
        log::info!("contacts: merged {merged} duplicate contacts, chosen by the person");
        Ok(merged)
    }

    /// The person says two contacts are two people.
    pub async fn duplicates_keep_apart(
        &self,
        caller: &Caller,
        pair: (String, String),
    ) -> Result<()> {
        require_user(caller)?;
        pass::keep_apart(self.db(), Pair::of(&pair.0, &pair.1), &clock::now()).await
    }

    /// The pass after a sync: merges the clear groups unless there are many (FR-007).
    pub async fn duplicates_pass(&self, caller: &Caller) -> Result<usize> {
        require_haex(caller)?;
        let merged = pass::automatic(self.db(), &clock::now()).await?;
        if merged > 0 {
            log::info!("contacts: merged {merged} duplicate contacts on their own");
        }
        Ok(merged)
    }
}
