//! The calls of the knowledge-base actions: the input a model gives, read on the runtime thread,
//! and the `brain-kb` operation it runs off the runtime, answered with `brain_kb::json`.

use brain_core::actor::Actor;
use brain_core::conflict::Decision;
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, DisagreementId, QuoteId, SourceId};
use brain_core::intake::{Check, Stage};
use brain_kb::json;
use brain_kb::propose::{self, ProposalOutcome};
use brain_kb::read::Query;
use brain_kb::recheck::Revalidation;
use brain_kb::{Env, KbError, KbResult};
use brain_run::error::RunError;
use brain_run::intake_runner::IntakeRunner;
use brain_run::ports::ModelPort;
use brain_run::recording::Recording;
use brain_store::db::Transactions;
use brain_store::wiki_repo::{PageKind, Recorded};
use serde_json::{json, Value};

use crate::brain::fetch_once::FetchOnce;
use crate::brain::model_port;

pub use super::input::parse_op;

/// One call, its input read.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Ask {
        question: String,
        expert: Option<String>,
    },
    Search {
        query: Query,
        expert: Option<String>,
    },
    WhereFrom(ClaimId),
    Verify(QuoteId),
    Disagreements {
        expert: Option<String>,
        /// With the settled ones, so that a decision can be corrected.
        settled: bool,
    },
    Viewpoints(String),
    /// The proposal as the model wrote it; `brain_kb::json::proposal_input` reads it.
    Propose(Value),
    Proposals(Option<Stage>),
    AddPage {
        expert: String,
        title: String,
        kind: PageKind,
    },
    Settle {
        disagreement: DisagreementId,
        verdict: Verdict,
    },
    RateSource {
        source: SourceId,
        level: Level,
        reasons: Vec<String>,
    },
    KeepFullCopy(SourceId),
}

/// What the user says about a disagreement.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Decided { decision: Decision, reason: String },
    FalseAlarm,
}

impl Op {
    /// The profile scope and access level the executor must verify on the same rights snapshot as
    /// the browser grant. Chat checks this before dispatch too, but a profile may change meanwhile.
    pub fn required_profile_scope(&self) -> (&'static str, bool) {
        match self {
            Self::Ask { .. }
            | Self::Search { .. }
            | Self::WhereFrom(_)
            | Self::Disagreements { .. }
            | Self::Viewpoints(_) => (super::KNOWLEDGE_READ_SCOPE, false),
            Self::Verify(_) => (super::KNOWLEDGE_READ_SCOPE, true),
            Self::Propose(_) => (super::KNOWLEDGE_PROPOSE_SCOPE, true),
            Self::Proposals(_) => (super::KNOWLEDGE_PROPOSE_SCOPE, false),
            Self::AddPage { .. }
            | Self::Settle { .. }
            | Self::RateSource { .. }
            | Self::KeepFullCopy(_) => (super::KNOWLEDGE_USER_SCOPE, true),
        }
    }

    /// Whether the call may fetch a source, so the profile's grant counts (host-ports rule 3).
    pub fn may_fetch(&self) -> bool {
        matches!(
            self,
            Self::Ask { .. } | Self::Verify(_) | Self::Propose(_) | Self::KeepFullCopy(_)
        )
    }
}

/// The claim a proposal became or now supports.
fn recorded_claim(recorded: &Recorded) -> Option<ClaimId> {
    match recorded {
        Recorded::NewClaim(id) => Some(*id),
        Recorded::AttachedSupport { to } | Recorded::ReleasedExisting { to } => Some(*to),
        Recorded::Rejected | Recorded::Pending => None,
    }
}

/// Proposes `input` with the help of `model` and says what the model did. Its help is optional
/// (FR-088): when it cannot be asked, or the checks refuse the structure it read from the text, the
/// proposal goes in as the caller wrote it.
fn propose(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    model: Option<&dyn ModelPort>,
    input: &Value,
) -> KbResult<(ProposalOutcome, Value)> {
    let parsed = Transactions::read(db, |r| json::proposal_input(r, actor, input))?;
    let Some(model) = model else {
        return Ok((propose::propose(db, env, actor, parsed)?, Value::Null));
    };
    // What the runner read serves the fallback too.
    let fetch = FetchOnce::new(env.fetch);
    let env = &Env {
        fetch: &fetch,
        ..*env
    };
    let recording = Recording {
        model,
        db,
        clock: env.clock,
        actor,
    };
    let runner = IntakeRunner {
        db,
        env,
        model: &recording,
        settings: model_port::SETTINGS,
    };
    let help = match runner.propose(actor, parsed.clone()) {
        Ok(outcome)
            if outcome.structured
                && outcome.proposal.stage == Stage::Rejected
                && outcome.proposal.checks.validation == Check::Failed =>
        {
            json!({ "structure_refused": outcome.proposal.rejection })
        }
        Ok(outcome) => {
            let help = json!({
                "structured": outcome.structured,
                "unusable": outcome.unusable,
            });
            return Ok((outcome.proposal, help));
        }
        // Only a call of the model fails with a port error of its own.
        Err(RunError::Port(error)) => {
            log::warn!("knowledge proposal goes in without the model: {error}");
            json!({ "failed": error.to_string() })
        }
        Err(RunError::Knowledge(error)) => return Err(error),
        Err(RunError::Store(error)) => return Err(error.into()),
        Err(other) => return Err(KbError::Invalid(other.to_string())),
    };
    Ok((propose::propose(db, env, actor, parsed)?, help))
}

/// Runs `op` as `actor`. Blocks: it reads, fetches, asks `model` and writes through `db`.
/// Without `reads` a proposal is answered without its claim, which can be one of others.
pub fn run(
    db: &impl Transactions,
    env: &Env<'_>,
    actor: &Actor,
    model: Option<&dyn ModelPort>,
    reads: bool,
    op: Op,
) -> KbResult<Value> {
    use brain_kb::{decide, full_copy, pages, proposals, ratings, read, recheck};
    Ok(match op {
        Op::Ask { question, expert } => {
            let answer = read::ask(db, env, actor, &question, expert.as_deref())?;
            json::claims_json(&answer.claims, &answer.gaps)
        }
        Op::Search { query, expert } => {
            let views = Transactions::read(db, |r| {
                read::search(r, env, actor, &query, expert.as_deref())
            })?;
            json::claims_json(&views, &[])
        }
        Op::WhereFrom(claim) => json::claim_json(&Transactions::read(db, |r| {
            read::where_from(r, env, actor, claim)
        })?),
        Op::Verify(quote) => match recheck::recheck_quote(db, env, actor, quote)? {
            Revalidation::NotPermitted { locator } => {
                return Err(KbError::Sources(
                    brain_core::error::PortError::NotPermitted { locator }.into(),
                ))
            }
            Revalidation::Checked(decisions) => {
                let outcomes: Vec<_> = decisions
                    .iter()
                    .map(|decision| decision.outcome().as_str())
                    .collect();
                match Transactions::read(db, |r| read::quote_origin(r, env, actor, quote)) {
                    Ok(view) => recheck_result(Some(json::recheck_json(&view)), &outcomes),
                    Err(error) => {
                        log::warn!(
                            "knowledge re-check committed but origin lookup failed: {error}"
                        );
                        recheck_result(None, &outcomes)
                    }
                }
            }
        },
        Op::Propose(input) => {
            let (outcome, help) = propose(db, env, actor, model, &input)?;
            let claim = match recorded_claim(&outcome.recorded).filter(|_| reads) {
                Some(id) => match Transactions::read(db, |r| read::where_from(r, env, actor, id)) {
                    Ok(claim) => Some(claim),
                    Err(error) => {
                        log::warn!(
                            "knowledge proposal recorded but claim enrichment failed: {error}"
                        );
                        None
                    }
                },
                None => None,
            };
            let mut result = json::proposal_json(&outcome, claim.as_ref());
            if !reads {
                // A finding names others' claims and says how they differ.
                result["findings"] = json!([]);
            }
            result["model"] = help;
            result
        }
        Op::Disagreements { expert, settled } => {
            json::disagreements_json(&Transactions::read(db, |r| {
                let list = if settled {
                    read::all_disagreements
                } else {
                    read::disagreements
                };
                list(r, env, actor, expert.as_deref())
            })?)
        }
        Op::Viewpoints(question) => json::viewpoints_json(
            &question,
            &Transactions::read(db, |r| read::viewpoints(r, env, actor, &question))?,
        ),
        Op::Proposals(stage) => {
            let found = Transactions::read(db, |r| proposals::proposals(r, actor, stage))?;
            json::proposals_json(&found)
        }
        Op::AddPage {
            expert,
            title,
            kind,
        } => json::page_json(&Transactions::write(db, |tx| {
            pages::add_page(tx, actor, &expert, &title, kind)
        })?),
        Op::Settle {
            disagreement,
            verdict,
        } => json::disagreement_json(&Transactions::write(db, |tx| match verdict {
            Verdict::Decided { decision, reason } => {
                decide::decide(tx, env, actor, disagreement, decision, &reason)
            }
            Verdict::FalseAlarm => decide::dismiss(tx, env, actor, disagreement),
        })?),
        Op::RateSource {
            source,
            level,
            reasons,
        } => {
            let rated = Transactions::write(db, |tx| {
                ratings::rate_source(tx, env, actor, source, level, &reasons)
            })?;
            json::source_rating_json(source, &rated)
        }
        Op::KeepFullCopy(source) => {
            json::keep_full_copy_json(&full_copy::keep_full_copy(db, env, actor, source)?)
        }
    })
}

fn recheck_result(origin: Option<Value>, outcomes: &[&str]) -> Value {
    match origin {
        Some(Value::Object(mut object)) => {
            object.insert("rechecked".into(), Value::Bool(true));
            object.insert("outcomes".into(), json!(outcomes));
            Value::Object(object)
        }
        _ => json!({ "rechecked": true, "outcomes": outcomes, "origin": null }),
    }
}

#[cfg(test)]
#[path = "ops_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "intake_tests.rs"]
mod intake_tests;
