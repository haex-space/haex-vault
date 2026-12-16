//! Which contacts of the address book are the same person (spec 119 FR-001 to FR-003): groups
//! that merge on their own, and pairs the person decides.
//!
//! Two contacts have a _clear_ match when they share a name and a number or an address (the rule
//! of spec 051 R8, in [`super::keys`]). A group merges on its own when every pair in it is clear,
//! each of its contacts has no other clear match in the address book, and none came in as a card; every other match, from a name alone to a
//! number alone, is an uncertain [`Pair`].

use std::collections::{BTreeMap, BTreeSet};

use super::keys::{same_name, same_reach, Keys};
use crate::contacts::model::OriginKind;

/// A contact as the search sees it.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: String,
    /// `created_at`, which picks the winner: every device must pick the same one.
    pub created_at: String,
    pub origin: OriginKind,
    pub keys: Keys,
}

/// Contacts that merge into the oldest of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub winner: String,
    /// In id order.
    pub losers: Vec<String>,
}

/// Two contacts the person decides on; `first` is the smaller id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pair {
    pub first: String,
    pub second: String,
}

impl Pair {
    pub fn of(a: &str, b: &str) -> Self {
        let (first, second) = if a <= b { (a, b) } else { (b, a) };
        Self {
            first: first.to_owned(),
            second: second.to_owned(),
        }
    }
}

/// What the search found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Merge on their own.
    pub clear: Vec<Group>,
    /// The person decides, in order.
    pub uncertain: Vec<Pair>,
}

/// How two candidates match.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Clear,
    Uncertain,
}

/// The last digits of a number: two numbers that match end the same way (spec 051 R8), so this is
/// what the search indexes them by.
fn phone_tail(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    let start = digits.len().saturating_sub(7);
    digits[start..].to_owned()
}

/// The pairs that share a name, a number tail or an address: the only ones worth comparing.
fn possible_pairs(candidates: &[Candidate]) -> BTreeSet<(usize, usize)> {
    let mut buckets: BTreeMap<(u8, String), Vec<usize>> = BTreeMap::new();
    for (index, candidate) in candidates.iter().enumerate() {
        for name in &candidate.keys.names {
            buckets.entry((0, name.clone())).or_default().push(index);
        }
        for phone in &candidate.keys.phones {
            buckets
                .entry((1, phone_tail(phone)))
                .or_default()
                .push(index);
        }
        for email in &candidate.keys.emails {
            buckets.entry((2, email.clone())).or_default().push(index);
        }
    }
    let mut pairs = BTreeSet::new();
    for members in buckets.values() {
        for (position, &a) in members.iter().enumerate() {
            for &b in &members[position + 1..] {
                if a != b {
                    pairs.insert((a.min(b), a.max(b)));
                }
            }
        }
    }
    pairs
}

fn edge(a: &Candidate, b: &Candidate) -> Option<Edge> {
    let name = same_name(&a.keys, &b.keys);
    let reach = same_reach(&a.keys, &b.keys);
    match (name, reach) {
        (true, true) => Some(Edge::Clear),
        (false, false) => None,
        _ => Some(Edge::Uncertain),
    }
}

/// Finds the groups that merge and the pairs to ask about. The result does not depend on the
/// order of `candidates`.
pub fn find_groups(candidates: &[Candidate]) -> Found {
    let mut edges: BTreeMap<(usize, usize), Edge> = BTreeMap::new();
    for (a, b) in possible_pairs(candidates) {
        if let Some(found) = edge(&candidates[a], &candidates[b]) {
            edges.insert((a, b), found);
        }
    }

    // Components of the clear matches.
    let mut parent: Vec<usize> = (0..candidates.len()).collect();
    fn root(parent: &mut [usize], mut node: usize) -> usize {
        while parent[node] != node {
            parent[node] = parent[parent[node]];
            node = parent[node];
        }
        node
    }
    for (&(a, b), &kind) in &edges {
        if kind == Edge::Clear {
            let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
            parent[ra.max(rb)] = ra.min(rb);
        }
    }
    let mut components: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..candidates.len() {
        let top = root(&mut parent, index);
        components.entry(top).or_default().push(index);
    }

    let mut clear = Vec::new();
    let mut in_group = BTreeSet::new();
    for members in components.values().filter(|members| members.len() > 1) {
        let clique = members.iter().enumerate().all(|(position, &a)| {
            members[position + 1..]
                .iter()
                .all(|&b| edges.get(&(a.min(b), a.max(b))) == Some(&Edge::Clear))
        });
        let came_as_card = members
            .iter()
            .any(|&member| candidates[member].origin == OriginKind::Card);
        // Spec 051 R8: a contact that has more than one clear candidate in the whole address book
        // is not decided on its own, so a clique of three is a question, not a group.
        let one_candidate_each = members.iter().all(|&member| {
            edges
                .iter()
                .filter(|(&(a, b), &kind)| kind == Edge::Clear && (a == member || b == member))
                .count()
                == 1
        });
        if clique && one_candidate_each && !came_as_card {
            in_group.extend(members.iter().copied());
            clear.push(group_of(candidates, members));
        }
    }
    clear.sort_by(|a, b| a.winner.cmp(&b.winner));

    // Every other match is a question, except a pair inside a group that merges.
    let uncertain: BTreeSet<Pair> = edges
        .keys()
        .filter(|(a, b)| {
            !(in_group.contains(a)
                && in_group.contains(b)
                && same_group(&clear, candidates, *a, *b))
        })
        .map(|&(a, b)| Pair::of(&candidates[a].id, &candidates[b].id))
        .collect();
    Found {
        clear,
        uncertain: uncertain.into_iter().collect(),
    }
}

fn group_of(candidates: &[Candidate], members: &[usize]) -> Group {
    let mut ordered: Vec<&Candidate> = members.iter().map(|&index| &candidates[index]).collect();
    ordered.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    let winner = ordered[0].id.clone();
    let mut losers: Vec<String> = ordered[1..].iter().map(|c| c.id.clone()).collect();
    losers.sort();
    Group { winner, losers }
}

fn same_group(clear: &[Group], candidates: &[Candidate], a: usize, b: usize) -> bool {
    clear.iter().any(|group| {
        let holds = |id: &str| group.winner == id || group.losers.iter().any(|loser| loser == id);
        holds(&candidates[a].id) && holds(&candidates[b].id)
    })
}

#[cfg(test)]
#[path = "groups_tests.rs"]
mod tests;
