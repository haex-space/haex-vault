//! The control loop of a vault session (research R8): which rule runs when. Every active rule runs
//! once after the vault opened (catch up), then after its interval, after a change in a watched
//! local place has been quiet for a moment, when the user asks, and, for a rule that waits for a
//! place, when the reachable devices change (FR-024). At most one run per rule and
//! [`MAX_RUNS`] runs at once; the loop and its runs end with the session.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::FutureExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::model::{SyncRule, SyncRuleDirection, SyncRuleOutcome};
use super::run::RunReport;
use super::run_log::SyncRuleRunCause;
use super::status::carry_conflicts;
use crate::files::SourceRef;
use crate::locks::lock_or_recover;

/// Runs of different rules at once.
pub const MAX_RUNS: usize = 2;
/// How long a watched place stays quiet before its rule runs.
pub const QUIET: Duration = Duration::from_secs(2);
/// The interval of a rule whose places are all on this device; the watcher does the rest.
pub const LOCAL_SAFETY: Duration = Duration::from_secs(60 * 60);
/// How often a place that could not be watched is tried again.
pub const WATCH_RETRY: Duration = Duration::from_secs(30);
/// How often the loop looks at the clock.
const TICK: Duration = Duration::from_secs(1);

/// What the commands ask of the loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Runs the rule now ("Jetzt abgleichen").
    Run(String),
    /// Rules were created, changed, paused or deleted.
    Reload,
    /// Stops the running run of the rule.
    Cancel(String),
    /// Releases the guard installed while a cancellation is being coordinated.
    ReleaseCancel(String),
    /// The reachable devices changed; rules that wait for a place try again.
    Wake,
}

/// What the loop needs from the session.
#[async_trait]
pub trait Runner: Send + Sync + 'static {
    /// The rules of this device.
    async fn rules(&self) -> Vec<SyncRule>;
    /// One run of `rule`, started for `cause`.
    async fn run(
        &self,
        rule: SyncRule,
        cause: SyncRuleRunCause,
        cancel: CancellationToken,
    ) -> RunReport;
    /// Tells the window that a rule (or, with `None`, the list) changed.
    fn changed(&self, rule_id: Option<String>);
    /// Watches the local places of `rule` that its runs copy from; `notify` hears each change.
    /// `None` when there is nothing local to watch. Dropping the handle stops it.
    fn watch(&self, rule: &SyncRule, notify: Arc<dyn Fn() + Send + Sync>) -> Option<Box<dyn Send>>;
}

/// What the loop shares with the commands.
#[derive(Default)]
pub struct Shared {
    pub running: HashSet<String>,
    /// The report of each rule's last run in this session.
    pub last: HashMap<String, RunReport>,
    /// Rules whose cancellation has been requested before the command reaches the loop.
    pub cancel_requested: HashSet<String>,
    /// How many callers hold each cancellation; its marks go with the last one.
    pub cancel_holders: HashMap<String, u32>,
    /// Cancellations the loop has received, for callers waiting before a destructive action.
    pub cancel_processed: HashSet<String>,
}

impl Shared {
    /// One more caller holds the cancellation of `id`.
    pub(super) fn hold_cancel(&mut self, id: &str) {
        let holders = self.cancel_holders.entry(id.to_owned()).or_insert(0);
        // The mark of an earlier caller still counts while that one holds it.
        if *holders == 0 {
            self.cancel_processed.remove(id);
        }
        *holders += 1;
        self.cancel_requested.insert(id.to_owned());
    }

    /// One caller less; `true` when nobody holds it any more.
    pub(super) fn release_cancel(&mut self, id: &str) -> bool {
        match self.cancel_holders.get_mut(id) {
            Some(holders) if *holders > 1 => {
                *holders -= 1;
                false
            }
            _ => {
                self.cancel_holders.remove(id);
                true
            }
        }
    }
}

/// Both places are on this device.
fn is_local(rule: &SyncRule) -> bool {
    let local = |source: &SourceRef| matches!(source, SourceRef::Device);
    local(&rule.source.location) && local(&rule.target.location)
}

/// The interval of `rule` (research R8).
pub fn interval_of(rule: &SyncRule) -> Duration {
    if is_local(rule) {
        LOCAL_SAFETY
    } else {
        Duration::from_secs(u64::from(rule.interval_secs))
    }
}

/// Runs until `token` is cancelled.
pub async fn control<R: Runner>(
    runner: Arc<R>,
    mut commands: UnboundedReceiver<Command>,
    shared: Arc<Mutex<Shared>>,
    token: CancellationToken,
) {
    let (changes_tx, mut changes) = unbounded_channel::<String>();
    let mut rules = runner.rules().await;
    let mut watches = watch_all(&*runner, &rules, &changes_tx);
    let mut watch_tried = Instant::now();
    // Watches replaced a moment ago: they still hold changes their debounce has not handed over.
    let mut retired: Vec<(Instant, Box<dyn Send>)> = Vec::new();
    let mut due: Vec<String> = Vec::new();
    // Why each due rule runs; the first reason wins.
    let mut causes: HashMap<String, SyncRuleRunCause> = HashMap::new();
    for rule in rules.iter().filter(|rule| rule.enabled) {
        queue(&mut due, &mut causes, &rule.id, SyncRuleRunCause::Startup);
    }
    let mut last_start: HashMap<String, Instant> = HashMap::new();
    let mut changed_at: BTreeMap<String, Instant> = BTreeMap::new();
    let mut cancels: HashMap<String, CancellationToken> = HashMap::new();
    let mut runs: JoinSet<(String, RunReport)> = JoinSet::new();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = token.cancelled() => break,
            Some(command) = commands.recv() => match command {
                Command::Run(id) => queue(&mut due, &mut causes, &id, SyncRuleRunCause::Manual),
                Command::Reload => {
                    let previous = rules;
                    rules = runner.rules().await;
                    watches = watch_all(&*runner, &rules, &changes_tx);
                    // A rule that is new, active again, or reset by a place/direction change runs
                    // once now. The store clears its state for the latter, so waiting for the old
                    // interval would leave the new rule without its first meeting.
                    for rule in rules.iter().filter(|rule| rule.enabled) {
                        let before = previous.iter().find(|old| old.id == rule.id);
                        if starts_after_reload(before, rule) || !last_start.contains_key(&rule.id) {
                            queue(&mut due, &mut causes, &rule.id, SyncRuleRunCause::Manual);
                        }
                    }
                    runner.changed(None);
                }
                Command::Cancel(id) => {
                    if let Some(cancel) = cancels.get(&id) {
                        cancel.cancel();
                    }
                    due.retain(|other| other != &id);
                    causes.remove(&id);
                    lock_or_recover(&shared)
                        .cancel_processed
                        .insert(id);
                }
                Command::ReleaseCancel(id) => {
                    let mut shared = lock_or_recover(&shared);
                    // Someone may have asked again since this release was sent.
                    if !shared.cancel_holders.contains_key(&id) {
                        shared.cancel_requested.remove(&id);
                        shared.cancel_processed.remove(&id);
                    }
                }
                Command::Wake => {
                    for rule in rules.iter().filter(|rule| {
                        rule.enabled
                            && matches!(
                                rule.last_outcome,
                                Some(SyncRuleOutcome::Waiting | SyncRuleOutcome::InvalidSource)
                            )
                    }) {
                        queue(&mut due, &mut causes, &rule.id, SyncRuleRunCause::Interval);
                    }
                }
            },
            Some(id) = changes.recv() => {
                changed_at.insert(id, Instant::now());
            }
            Some(joined) = runs.join_next(), if !runs.is_empty() => {
                if let Ok((id, report)) = joined {
                    cancels.remove(&id);
                    {
                        let mut shared = lock_or_recover(&shared);
                        shared.running.remove(&id);
                        let mut report = report;
                        carry_conflicts(shared.last.get(&id), &mut report);
                        shared.last.insert(id.clone(), report);
                    }
                    // The rule row changed with the result.
                    rules = runner.rules().await;
                    // A watched folder that was deleted and made again is watched anew. The new
                    // watch starts before the old one is dropped, so no change is missed.
                    if let Some(rule) = rules.iter().find(|rule| rule.id == id && rule.enabled) {
                        let old = match watch_rule(&*runner, rule, &changes_tx) {
                            Some(watch) => watches.insert(id.clone(), watch),
                            None => watches.remove(&id),
                        };
                        retired.extend(old.map(|old| (Instant::now(), old)));
                    }
                    runner.changed(Some(id));
                }
            }
            _ = tick.tick() => {}
        }
        let now = Instant::now();
        retired.retain(|(since, _)| now.duration_since(*since) < QUIET);
        // A folder that was missing (a drive not plugged in yet) is tried again; once it is
        // watched its rule runs, for what changed before.
        if now.duration_since(watch_tried) >= WATCH_RETRY {
            watch_tried = now;
            for rule in rules.iter().filter(|rule| rule.enabled && on_device(rule)) {
                if watches.contains_key(&rule.id) {
                    continue;
                }
                if let Some(watch) = watch_rule(&*runner, rule, &changes_tx) {
                    watches.insert(rule.id.clone(), watch);
                    changed_at.insert(rule.id.clone(), now);
                }
            }
        }
        let quiet: Vec<String> = changed_at
            .iter()
            .filter(|(_, at)| now.duration_since(**at) >= QUIET)
            .map(|(id, _)| id.clone())
            .collect();
        for id in quiet {
            // A rule with a place on the network is asked for by changes no more often than its
            // interval: each run lists the whole place, and a folder that changes all the time
            // would keep a provider busy until it limits the account.
            let spare = rules.iter().find(|rule| rule.id == id).is_some_and(|rule| {
                !is_local(rule)
                    && last_start
                        .get(&id)
                        .is_some_and(|at| now.duration_since(*at) < interval_of(rule))
            });
            if spare {
                continue;
            }
            changed_at.remove(&id);
            queue(&mut due, &mut causes, &id, SyncRuleRunCause::Watch);
        }
        for rule in rules.iter().filter(|rule| rule.enabled) {
            let late = last_start
                .get(&rule.id)
                .is_some_and(|at| now.duration_since(*at) >= interval_of(rule));
            if late && !cancels.contains_key(&rule.id) {
                queue(&mut due, &mut causes, &rule.id, SyncRuleRunCause::Interval);
            }
        }
        let mut waiting = Vec::new();
        for id in due.drain(..) {
            if lock_or_recover(&shared).cancel_requested.contains(&id) {
                causes.remove(&id);
                continue;
            }
            let Some(rule) = rules.iter().find(|rule| rule.id == id && rule.enabled) else {
                causes.remove(&id);
                continue;
            };
            if cancels.contains_key(&id) || runs.len() >= MAX_RUNS {
                waiting.push(id);
                continue;
            }
            let cause = causes.remove(&id).unwrap_or(SyncRuleRunCause::Interval);
            let cancel = token.child_token();
            cancels.insert(id.clone(), cancel.clone());
            last_start.insert(id.clone(), now);
            // Changes up to now are part of this run.
            changed_at.remove(&id);
            lock_or_recover(&shared).running.insert(id.clone());
            runner.changed(Some(id.clone()));
            let (runner, rule) = (Arc::clone(&runner), rule.clone());
            runs.spawn(async move {
                let id = rule.id.clone();
                let report = std::panic::AssertUnwindSafe(runner.run(rule, cause, cancel))
                    .catch_unwind()
                    .await
                    .unwrap_or_else(|_| {
                        log::warn!("file_sync: a run of {id} panicked");
                        RunReport::stopped(SyncRuleOutcome::Error, "rule run panicked")
                    });
                (id, report)
            });
        }
        due = waiting;
    }
    drop((watches, retired));
    for cancel in cancels.values() {
        cancel.cancel();
    }
    while runs.join_next().await.is_some() {}
    lock_or_recover(&shared).running.clear();
    lock_or_recover(&shared).cancel_requested.clear();
    lock_or_recover(&shared).cancel_processed.clear();
    lock_or_recover(&shared).cancel_holders.clear();
}

/// Makes `id` due for `cause`, unless it is due already.
fn queue(
    due: &mut Vec<String>,
    causes: &mut HashMap<String, SyncRuleRunCause>,
    id: &str,
    cause: SyncRuleRunCause,
) {
    if !due.iter().any(|other| other == id) {
        due.push(id.to_owned());
    }
    causes.entry(id.to_owned()).or_insert(cause);
}

fn starts_after_reload(before: Option<&SyncRule>, rule: &SyncRule) -> bool {
    before.is_some_and(|before| {
        !before.enabled
            || before.source != rule.source
            || before.target != rule.target
            || before.direction != rule.direction
    })
}

/// Whether a place a run of `rule` copies from is on this device, so there is something to watch.
fn on_device(rule: &SyncRule) -> bool {
    rule.source.location == SourceRef::Device
        || (rule.direction == SyncRuleDirection::Both && rule.target.location == SourceRef::Device)
}

fn watch_rule<R: Runner>(
    runner: &R,
    rule: &SyncRule,
    changes: &tokio::sync::mpsc::UnboundedSender<String>,
) -> Option<Box<dyn Send>> {
    let (changes, id) = (changes.clone(), rule.id.clone());
    runner.watch(
        rule,
        Arc::new(move || {
            let _ = changes.send(id.clone());
        }),
    )
}

fn watch_all<R: Runner>(
    runner: &R,
    rules: &[SyncRule],
    changes: &tokio::sync::mpsc::UnboundedSender<String>,
) -> HashMap<String, Box<dyn Send>> {
    rules
        .iter()
        .filter(|rule| rule.enabled)
        .filter_map(|rule| Some((rule.id.clone(), watch_rule(runner, rule, changes)?)))
        .collect()
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
