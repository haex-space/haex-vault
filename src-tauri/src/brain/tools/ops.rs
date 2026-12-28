//! The calls of the knowledge-base actions: the input a model gives, read on the runtime thread,
//! and the `brain-kb` operation it runs off the runtime, answered with `brain_kb::json`.

use brain_core::actor::Actor;
use brain_core::claim::Atom;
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
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    ADD_PAGE, ASK, DECIDE, DISAGREEMENTS, KEEP_FULL_COPY, PROPOSALS, PROPOSE, RATE_SOURCE, SEARCH,
    VERIFY, VIEWPOINTS, WHERE_FROM,
};
use crate::brain::fetch_once::FetchOnce;
use crate::brain::model_port;
use crate::chat::tools::native_action::NativeError;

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
    Disagreements(Option<String>),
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
            | Self::Disagreements(_)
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskInput {
    question: String,
    expert: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    terms: Option<String>,
    subject: Option<Atom>,
    property: Option<Atom>,
    #[serde(default)]
    scope: Vec<Atom>,
    expert: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ClaimInput {
    claim_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct QuoteInput {
    quote_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DisagreementsInput {
    expert: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewpointsInput {
    question: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DecisionInput {
    Trust,
    HoldBoth,
    OwnPosition,
    FalseAlarm,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DecideInput {
    disagreement_id: Uuid,
    decision: DecisionInput,
    claim_id: Option<Uuid>,
    position: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalsInput {
    stage: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddPageInput {
    expert: String,
    title: String,
    kind: Option<PageKind>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RateInput {
    source_id: Uuid,
    level: Level,
    reasons: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SourceInput {
    source_id: Uuid,
}

fn parse<T: for<'de> Deserialize<'de>>(input: Value) -> Result<T, NativeError> {
    serde_json::from_value(input)
        .map_err(|error| NativeError::invalid_input(None, error.to_string()))
}

/// Reads the input of `action_id`; `None` for an id that is no knowledge-base action.
pub fn parse_op(action_id: &str, input: Value) -> Option<Result<Op, NativeError>> {
    Some(match action_id {
        ASK => parse::<AskInput>(input).map(|i| Op::Ask {
            question: i.question,
            expert: i.expert,
        }),
        SEARCH => parse::<SearchInput>(input).and_then(search_op),
        WHERE_FROM => {
            parse::<ClaimInput>(input).map(|i| Op::WhereFrom(ClaimId::from_uuid(i.claim_id)))
        }
        VERIFY => parse::<QuoteInput>(input).map(|i| Op::Verify(QuoteId::from_uuid(i.quote_id))),
        DISAGREEMENTS => parse::<DisagreementsInput>(input).map(|i| Op::Disagreements(i.expert)),
        VIEWPOINTS => parse::<ViewpointsInput>(input).map(|i| Op::Viewpoints(i.question)),
        PROPOSE => Ok(Op::Propose(input)),
        PROPOSALS => parse::<ProposalsInput>(input).and_then(|i| match i.stage {
            None => Ok(Op::Proposals(None)),
            Some(name) => Stage::parse(&name)
                .map(|s| Op::Proposals(Some(s)))
                .ok_or_else(|| {
                    NativeError::invalid_input(
                        Some("stage"),
                        "the stage is proposed, checked, integrated or rejected",
                    )
                }),
        }),
        ADD_PAGE => parse::<AddPageInput>(input).map(|i| Op::AddPage {
            expert: i.expert,
            title: i.title,
            kind: i.kind.unwrap_or(PageKind::Concept),
        }),
        DECIDE => parse::<DecideInput>(input).and_then(settle_op),
        RATE_SOURCE => parse::<RateInput>(input).map(|i| Op::RateSource {
            source: SourceId::from_uuid(i.source_id),
            level: i.level,
            reasons: i.reasons,
        }),
        KEEP_FULL_COPY => {
            parse::<SourceInput>(input).map(|i| Op::KeepFullCopy(SourceId::from_uuid(i.source_id)))
        }
        _ => return None,
    })
}

/// A field that does not belong to the decision is refused: leaving it out would record less than
/// the user approved.
fn settle_op(input: DecideInput) -> Result<Op, NativeError> {
    let decision = match (input.decision, input.claim_id, input.position) {
        (DecisionInput::Trust, Some(claim), None) => {
            Some(Decision::Trust(ClaimId::from_uuid(claim)))
        }
        (DecisionInput::HoldBoth, None, None) => Some(Decision::HoldBoth),
        (DecisionInput::OwnPosition, None, Some(text)) => Some(Decision::OwnPosition(text)),
        (DecisionInput::FalseAlarm, None, None) => None,
        _ => return Err(NativeError::invalid_input(
            None,
            "trust needs claimId, own_position needs position, and no other decision takes them",
        )),
    };
    let verdict = match (decision, input.reason) {
        (Some(decision), Some(reason)) => Verdict::Decided { decision, reason },
        (None, None) => Verdict::FalseAlarm,
        (Some(_), None) => {
            return Err(NativeError::invalid_input(
                Some("reason"),
                "a decision needs the user's reason",
            ))
        }
        (None, Some(_)) => {
            return Err(NativeError::invalid_input(
                Some("reason"),
                "a false alarm is recorded without a reason",
            ))
        }
    };
    Ok(Op::Settle {
        disagreement: DisagreementId::from_uuid(input.disagreement_id),
        verdict,
    })
}

fn search_op(input: SearchInput) -> Result<Op, NativeError> {
    let query = match (input.terms, input.subject) {
        (Some(terms), None) if input.property.is_none() && input.scope.is_empty() => {
            Query::Terms(terms)
        }
        (None, Some(subject)) => Query::Structured {
            subject,
            property: input.property,
            scope: input.scope,
        },
        _ => {
            return Err(NativeError::invalid_input(
                None,
                "give either terms, or a subject with an optional property and scope",
            ))
        }
    };
    Ok(Op::Search {
        query,
        expert: input.expert,
    })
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
            result["model"] = help;
            result
        }
        Op::Disagreements(expert) => json::disagreements_json(&Transactions::read(db, |r| {
            read::disagreements(r, env, actor, expert.as_deref())
        })?),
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
