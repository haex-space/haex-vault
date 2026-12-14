//! What a check is, what it can end as, and the list of suites (spec 111 R5).
//!
//! A [`Suite`] is a list of [`Check`]s. A check has a stable id (the row of the merged table of the
//! reports), may depend on earlier checks, has a deadline, and ends as one [`Outcome`]. The runner
//! (stage C) walks the checks in order; this module only defines them and checks the list.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// What a running check returns.
pub type CheckFuture = Pin<Box<dyn Future<Output = Outcome> + Send>>;

/// What a check does when it runs. A closure, so a check can hold what it needs from the app.
pub type RunFn = Box<dyn Fn(Progress) -> CheckFuture + Send + Sync>;

/// Where a running check is. A check notes each step it starts, so that when its deadline passes the
/// runner can say where it stopped.
#[derive(Debug, Clone, Default)]
pub struct Progress(Arc<Mutex<Option<String>>>);

impl Progress {
    /// Notes the step the check is starting.
    pub fn step(&self, text: impl Into<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(text.into());
    }

    /// The last step noted, `None` before the first.
    pub fn last(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// How one check ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Passed,
    /// A passing check with the detail it observed.
    PassedWithDetail {
        detail: String,
    },
    /// `tried` is what the check did, `seen` what it found instead of what it expected.
    Failed {
        tried: String,
        seen: String,
    },
    /// Not run because something it needs did not work, or the person stopped the run.
    Skipped {
        reason: String,
    },
    /// This device cannot do what the check looks at (no camera on a desktop, say).
    NotApplicable {
        reason: String,
    },
    /// A number, with the target of the specification when there is one.
    Measurement {
        value: f64,
        unit: String,
        target: Option<f64>,
    },
}

impl Outcome {
    /// The name stored in `selftest_results_no_sync.outcome` and written to the report.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::PassedWithDetail { .. } => "passed",
            Self::Failed { .. } => "failed",
            Self::Skipped { .. } => "skipped",
            Self::NotApplicable { .. } => "not_applicable",
            Self::Measurement { .. } => "measurement",
        }
    }
}

/// One check of a suite.
pub struct Check {
    /// Stable, unique over all suites: `<suite>.<check>`.
    pub id: &'static str,
    /// The readable name.
    pub name: &'static str,
    /// Ids of earlier checks that have to pass for this one to run.
    pub depends_on: &'static [&'static str],
    /// How long the check may take; the runner stops it after this and records where it stood.
    pub deadline: Duration,
    pub run: RunFn,
}

/// A group of checks that belong together (`platform`, `files`, `media`, `vectors`, `memory`).
pub struct Suite {
    pub id: &'static str,
    pub checks: Vec<Check>,
}

/// Whether the list is usable: ids are unique over all suites, and every dependency names a check
/// that comes earlier in the list. The error names the offending id.
pub fn validate(suites: &[Suite]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for check in suites.iter().flat_map(|suite| &suite.checks) {
        for dependency in check.depends_on {
            if !seen.contains(dependency) {
                return Err(format!(
                    "{} depends on {dependency}, which is not an earlier check",
                    check.id
                ));
            }
        }
        if !seen.insert(check.id) {
            return Err(format!("the check id {} is used twice", check.id));
        }
    }
    Ok(())
}
