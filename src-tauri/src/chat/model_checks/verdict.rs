//! What the answer of each check means (spec 113, research R8): pure functions over what a request
//! returned, so the rules are tested with recorded outputs and no model (FR-008).

use super::requests::{tool, TOOL_NAME};
use super::store::{FailureKind, Status};
use crate::chat::eval::runner::Answer;
use crate::chat::eval::scoring::valid_against;
use crate::llm::llamacpp::formats::{leftover_markup, LeftoverKind};

/// How a check that got an answer ended. An engine error is no verdict: the run records it as `error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) status: Status,
    pub(crate) failure_kind: Option<FailureKind>,
    /// The fixed marker a leak matched.
    pub(crate) marker: Option<&'static str>,
}

impl Verdict {
    const PASSED: Verdict = Verdict {
        status: Status::Passed,
        failure_kind: None,
        marker: None,
    };

    fn failed(kind: FailureKind) -> Verdict {
        Verdict {
            status: Status::Failed,
            failure_kind: Some(kind),
            marker: None,
        }
    }
}

/// A tool call or thinking left in the answer text, whichever check asked.
fn leak(text: &str) -> Option<Verdict> {
    leftover_markup(text).map(|leftover| Verdict {
        marker: Some(leftover.marker),
        ..Verdict::failed(match leftover.kind {
            LeftoverKind::Tool => FailureKind::LeakedToolCall,
            LeftoverKind::Thinking => FailureKind::LeakedThinking,
        })
    })
}

/// The tool check: markup in the answer, then no call, then a call of another tool or with an input the
/// schema rejects, then passed.
pub(crate) fn tool_call(answer: &Answer) -> Verdict {
    if let Some(verdict) = leak(&answer.text) {
        return verdict;
    }
    let Some(call) = answer.calls.first() else {
        return Verdict::failed(FailureKind::NoCall);
    };
    if call.name == TOOL_NAME && valid_against(&tool().input_schema, &call.input) {
        Verdict::PASSED
    } else {
        Verdict::failed(FailureKind::CallNotValid)
    }
}

#[cfg(test)]
#[path = "verdict_tests.rs"]
mod verdict_tests;
