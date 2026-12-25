//! The search over the whole address book, what the person sees of it, and the passes that merge
//! (spec 119 FR-006, FR-007, FR-010).

use std::collections::{BTreeMap, BTreeSet};

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::Serialize;
use ts_rs::TS;

use super::groups::{find_groups, Candidate, Found, Group, Pair};
use super::kept_apart;
use super::keys::{keys, Keys};
use super::merge::{check_group, merge_group};
use crate::contacts::model::OriginKind;
use crate::contacts::redirects::{self, MERGED_INTO_KIND};
use crate::contacts::store;
use crate::error::{HaexError, Result};
use crate::storage::query::Query;
use crate::vault_gate::VaultDb;

/// A contact as the overview shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "DuplicateContact"
)]
#[serde(rename_all = "camelCase")]
pub struct ContactView {
    pub id: String,
    pub name: String,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    pub origin_kind: OriginKind,
    pub created_at: String,
}

/// Contacts that merge into the first one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "DuplicateGroup"
)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub winner: ContactView,
    pub losers: Vec<ContactView>,
}

/// Two contacts the person decides on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "DuplicatePair"
)]
#[serde(rename_all = "camelCase")]
pub struct PairView {
    pub first: ContactView,
    pub second: ContactView,
}

/// What "Merge duplicates" shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(
    export,
    export_to = "../../src/types/bindings/",
    rename = "DuplicatesOverview"
)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// Merge on their own, unless [`Self::held_back`].
    pub clear: Vec<GroupView>,
    pub uncertain: Vec<PairView>,
    /// So many would merge at once that the person confirms them first (FR-007).
    pub held_back: bool,
}

/// The address book as the search sees it.
struct Scan {
    found: Found,
    views: BTreeMap<String, ContactView>,
    keys: BTreeMap<String, Keys>,
    created: BTreeMap<String, String>,
    /// The contacts of the address book, without the own one.
    total: usize,
    /// The contacts each phone (by vault device) is linked to.
    linked: BTreeMap<String, BTreeSet<String>>,
}

fn scan(q: &mut impl Query) -> Result<Scan> {
    let created: BTreeMap<String, String> = q
        .query_map("SELECT id, created_at FROM haex_contacts", &[], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .into_iter()
        .collect();
    let mut views = BTreeMap::new();
    let mut all_keys = BTreeMap::new();
    let mut group_scopes = BTreeMap::<String, BTreeSet<String>>::new();
    let mut candidates = Vec::new();
    for header in store::headers(q)?.into_iter().filter(|h| !h.is_self) {
        let phones: Vec<&str> = header.phones.iter().map(String::as_str).collect();
        let emails: Vec<&str> = header.emails.iter().map(String::as_str).collect();
        let found = keys(
            Some(&header.name),
            header.given_name.as_deref(),
            header.family_name.as_deref(),
            &phones,
            &emails,
        );
        let created_at = created.get(&header.id).cloned().unwrap_or_default();
        candidates.push(Candidate {
            id: header.id.clone(),
            created_at: created_at.clone(),
            origin: header.origin_kind,
            keys: found.clone(),
        });
        all_keys.insert(header.id.clone(), found);
        group_scopes.insert(header.id.clone(), header.groups.iter().cloned().collect());
        views.insert(
            header.id.clone(),
            ContactView {
                id: header.id,
                name: header.name,
                phones: header.phones,
                emails: header.emails,
                origin_kind: header.origin_kind,
                created_at,
            },
        );
    }
    let total = candidates.len();
    let mut linked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (device, contact) in q.query_map(
        "SELECT vault_device_uuid, contact_id FROM haex_contacts_phone_links",
        &[],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )? {
        linked.entry(device).or_default().insert(contact);
    }
    let mut found = find_groups(&candidates);
    // A background merge must not grant an extension access to data from another group. A clear
    // match across different group memberships is presented for explicit user review instead.
    let mut auto_clear = Vec::new();
    for mut group in found.clear.drain(..) {
        let winner_groups = &group_scopes[&group.winner];
        let mut safe_losers = Vec::new();
        for loser in group.losers {
            let pair = Pair::of(&group.winner, &loser);
            let digest = kept_apart::digest(&all_keys[&pair.first], &all_keys[&pair.second]);
            if kept_apart::is_kept(q, &pair, &digest)? {
                continue;
            }
            if winner_groups == &group_scopes[&loser] {
                safe_losers.push(loser);
            } else {
                found.uncertain.push(pair);
            }
        }
        if !safe_losers.is_empty() {
            group.losers = safe_losers;
            // A group that cannot merge would abort the pass for all others: ask about it instead.
            match check_group(q, &group) {
                Ok(()) => auto_clear.push(group),
                Err(HaexError::ContactsInvalid { .. }) => found.uncertain.extend(
                    group
                        .losers
                        .iter()
                        .map(|loser| Pair::of(&group.winner, loser)),
                ),
                Err(error) => return Err(error),
            }
        }
    }
    found.clear = auto_clear;
    let mut kept = Vec::new();
    for pair in std::mem::take(&mut found.uncertain) {
        let digest = kept_apart::digest(&all_keys[&pair.first], &all_keys[&pair.second]);
        if !kept_apart::is_kept(q, &pair, &digest)? {
            kept.push(pair);
        }
    }
    found.uncertain = kept;
    Ok(Scan {
        found,
        views,
        keys: all_keys,
        created,
        total,
        linked,
    })
}

/// The limit of spec 051 R9: more than 10 contacts and more than 10 % of `total` (see [`denominator`]).
pub fn held_back(total: usize, merged_away: usize) -> bool {
    merged_away > 10 && merged_away * 10 > total
}

/// What the limit counts against (FR-007, 051 R9): the address book, or fewer when a phone the
/// groups touch is linked to fewer contacts; the smallest such count decides, so a pass cannot
/// take a big share of one phone's contacts even in a big address book.
fn denominator(scan: &Scan, groups: &[Group]) -> usize {
    let touched: BTreeSet<&str> = groups
        .iter()
        .flat_map(|group| std::iter::once(&group.winner).chain(&group.losers))
        .map(String::as_str)
        .collect();
    scan.linked
        .values()
        .filter(|contacts| contacts.iter().any(|id| touched.contains(id.as_str())))
        .map(BTreeSet::len)
        .fold(scan.total, usize::min)
}

fn clear_held_back(scan: &Scan) -> bool {
    held_back(
        denominator(scan, &scan.found.clear),
        losers_of(&scan.found.clear),
    )
}

fn losers_of(groups: &[Group]) -> usize {
    groups.iter().map(|group| group.losers.len()).sum()
}

fn group_view(scan: &Scan, group: &Group) -> GroupView {
    GroupView {
        winner: scan.views[&group.winner].clone(),
        losers: group
            .losers
            .iter()
            .map(|id| scan.views[id].clone())
            .collect(),
    }
}

/// What the person sees: the groups and the pairs, and whether the groups wait for a confirmation.
pub fn overview(q: &mut impl Query) -> Result<Overview> {
    let scan = scan(q)?;
    Ok(Overview {
        held_back: clear_held_back(&scan),
        clear: scan
            .found
            .clear
            .iter()
            .map(|group| group_view(&scan, group))
            .collect(),
        uncertain: scan
            .found
            .uncertain
            .iter()
            .map(|pair| PairView {
                first: scan.views[&pair.first].clone(),
                second: scan.views[&pair.second].clone(),
            })
            .collect(),
    })
}

fn merge_all(tx: &mut CrdtTransaction<'_>, groups: &[Group], now: &str) -> Result<usize> {
    let mut merged = 0;
    for group in groups {
        merge_group(tx, group, now)?;
        merged += group.losers.len();
    }
    Ok(merged)
}

/// A peer can send a value update for a contact after another device merged it. Keep those late
/// values on the visible survivor instead of leaving them on a hidden redirect row.
pub(crate) fn reconcile_redirected_values(tx: &mut CrdtTransaction<'_>) -> Result<()> {
    let losers: BTreeSet<String> = tx
        .query_map(
            "SELECT DISTINCT contact_id FROM haex_contacts_values WHERE kind = ?1",
            params![MERGED_INTO_KIND],
            |row| row.get(0),
        )?
        .into_iter()
        .collect();
    for loser in losers {
        let winner = redirects::canonical_id(tx, &loser)?;
        if winner == loser {
            continue;
        }
        tx.execute(
            "UPDATE haex_contacts_values SET contact_id = ?1 \
             WHERE contact_id = ?2 AND kind <> ?3",
            params![winner, loser, MERGED_INTO_KIND],
        )?;
    }
    Ok(())
}

/// The pass that runs on its own (FR-007): merges the clear groups unless there are so many that
/// the person confirms them first. Returns how many contacts merged away.
pub async fn automatic(db: &VaultDb, now: &str) -> Result<usize> {
    let now = now.to_owned();
    db.write(move |tx| {
        reconcile_redirected_values(tx).map_err(haex_crdt::Error::from)?;
        let scan = scan(tx).map_err(haex_crdt::Error::from)?;
        if clear_held_back(&scan) {
            return Ok(0);
        }
        merge_all(tx, &scan.found.clear, &now).map_err(haex_crdt::Error::from)
    })
    .await
}

/// What the person chose: the groups by their winner, and uncertain pairs. Only a group or a pair
/// the search finds now is merged; the rest is ignored. Returns how many contacts merged away.
pub async fn merge_selected(
    db: &VaultDb,
    selected_groups: Vec<(String, Vec<String>)>,
    pairs: Vec<Pair>,
    keep_apart_pairs: Vec<Pair>,
    now: &str,
) -> Result<usize> {
    let now = now.to_owned();
    db.write(move |tx| {
        reconcile_redirected_values(tx).map_err(haex_crdt::Error::from)?;
        let scan = scan(tx).map_err(haex_crdt::Error::from)?;
        for pair in &keep_apart_pairs {
            if scan.found.uncertain.contains(pair) {
                let digest = kept_apart::digest(&scan.keys[&pair.first], &scan.keys[&pair.second]);
                kept_apart::keep(tx, pair, &digest, &now).map_err(haex_crdt::Error::from)?;
            }
        }
        let mut edges = BTreeMap::<String, BTreeSet<String>>::new();
        for (winner, expected_losers) in &selected_groups {
            let Some(group) = scan.found.clear.iter().find(|group| {
                &group.winner == winner
                    && group.losers.iter().cloned().collect::<BTreeSet<_>>()
                        == expected_losers.iter().cloned().collect()
            }) else {
                continue;
            };
            for loser in &group.losers {
                edges
                    .entry(group.winner.clone())
                    .or_default()
                    .insert(loser.clone());
                edges
                    .entry(loser.clone())
                    .or_default()
                    .insert(group.winner.clone());
            }
        }
        for pair in pairs
            .iter()
            .filter(|pair| scan.found.uncertain.contains(pair))
        {
            edges
                .entry(pair.first.clone())
                .or_default()
                .insert(pair.second.clone());
            edges
                .entry(pair.second.clone())
                .or_default()
                .insert(pair.first.clone());
        }

        // A selected pair can overlap another selection. Merge each connected component once so
        // a contact selected as a loser cannot be deleted before its other values are transferred.
        let mut visited = BTreeSet::new();
        let mut groups = Vec::new();
        for start in edges.keys() {
            if !visited.insert(start.clone()) {
                continue;
            }
            let mut component = BTreeSet::from([start.clone()]);
            let mut pending = vec![start.clone()];
            while let Some(current) = pending.pop() {
                for next in &edges[&current] {
                    if visited.insert(next.clone()) {
                        component.insert(next.clone());
                        pending.push(next.clone());
                    }
                }
            }
            if component.len() < 2 {
                continue;
            }
            let winner = component
                .iter()
                .min_by_key(|id| {
                    (
                        scan.created.get(*id).cloned().unwrap_or_default(),
                        (*id).clone(),
                    )
                })
                .expect("a component has at least two contacts")
                .clone();
            groups.push(Group {
                winner: winner.clone(),
                losers: component.into_iter().filter(|id| id != &winner).collect(),
            });
        }
        // One group that cannot merge is left out; it is an error only when nothing else is left.
        let mut mergeable = Vec::new();
        let mut refused = None;
        for group in groups {
            match check_group(tx, &group) {
                Ok(()) => mergeable.push(group),
                Err(error @ HaexError::ContactsInvalid { .. }) => refused = Some(error),
                Err(error) => return Err(error.into()),
            }
        }
        if let Some(error) = refused {
            if mergeable.is_empty() && keep_apart_pairs.is_empty() {
                return Err(error.into());
            }
        }
        merge_all(tx, &mergeable, &now).map_err(Into::into)
    })
    .await
}

/// Remembers that the person kept a pair apart (FR-008).
pub async fn keep_apart(db: &VaultDb, pair: Pair, now: &str) -> Result<()> {
    let scan = db.read(|q| scan(q).map_err(Into::into)).await?;
    let (Some(first), Some(second)) = (scan.keys.get(&pair.first), scan.keys.get(&pair.second))
    else {
        return Ok(());
    };
    let digest = kept_apart::digest(first, second);
    let now = now.to_owned();
    db.write(move |tx| kept_apart::keep(tx, &pair, &digest, &now).map_err(Into::into))
        .await
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;
