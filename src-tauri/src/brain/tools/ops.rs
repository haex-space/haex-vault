//! The calls of the knowledge-base actions: the input a model gives, read on the runtime thread,
//! and the `brain-kb` operation it runs off the runtime, answered with `brain_kb::json`.

use brain_core::actor::Actor;
use brain_core::claim::Atom;
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, QuoteId, SourceId};
use brain_core::intake::Stage;
use brain_kb::json;
use brain_kb::read::Query;
use brain_kb::recheck::Revalidation;
use brain_kb::{Env, KbError, KbResult};
use brain_store::db::Transactions;
use brain_store::wiki_repo::{PageKind, Recorded, StoredProposal};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    ADD_PAGE, ASK, KEEP_FULL_COPY, PROPOSALS, PROPOSE, RATE_SOURCE, SEARCH, VERIFY, WHERE_FROM,
};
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
    /// The proposal as the model wrote it; `brain_kb::json::proposal_input` reads it.
    Propose(Value),
    Proposals(Option<Stage>),
    AddPage {
        expert: String,
        title: String,
        kind: PageKind,
    },
    RateSource {
        source: SourceId,
        level: Level,
        reasons: Vec<String>,
    },
    KeepFullCopy(SourceId),
}

impl Op {
    /// The profile scope and access level the executor must verify on the same rights snapshot as
    /// the browser grant. Chat checks this before dispatch too, but a profile may change meanwhile.
    pub fn required_profile_scope(&self) -> (&'static str, bool) {
        match self {
            Self::Ask { .. } | Self::Search { .. } | Self::WhereFrom(_) => {
                (super::KNOWLEDGE_READ_SCOPE, false)
            }
            Self::Verify(_) => (super::KNOWLEDGE_READ_SCOPE, true),
            Self::Propose(_) => (super::KNOWLEDGE_PROPOSE_SCOPE, true),
            Self::Proposals(_) => (super::KNOWLEDGE_PROPOSE_SCOPE, false),
            Self::AddPage { .. } | Self::RateSource { .. } | Self::KeepFullCopy(_) => {
                (super::KNOWLEDGE_USER_SCOPE, true)
            }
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

/// A proposal as `brain_proposals` lists it.
fn proposal_entry(proposal: &StoredProposal) -> Value {
    json!({
        "proposal": proposal.id.to_string(),
        "stage": proposal.stage.as_str(),
        "actor": proposal.actor,
        "checks": proposal.check_results,
        "rejection": proposal.rejection_reason,
        "claim": proposal.claim_id.map(|id| id.to_string()),
        "proposed_at": json::time(proposal.proposed_at),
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

/// Runs `op` as `actor`. Blocks: it reads, fetches and writes through `db`.
pub fn run(db: &impl Transactions, env: &Env<'_>, actor: &Actor, op: Op) -> KbResult<Value> {
    use brain_kb::{full_copy, pages, proposals, propose, ratings, read, recheck};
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
            let parsed = Transactions::read(db, |r| json::proposal_input(r, actor, &input))?;
            let outcome = propose::propose(db, env, actor, parsed)?;
            let claim = match recorded_claim(&outcome.recorded) {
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
            json::proposal_json(&outcome, claim.as_ref())
        }
        Op::Proposals(stage) => {
            let found = Transactions::read(db, |r| proposals::proposals(r, actor, stage))?;
            json!({ "proposals": found.iter().map(proposal_entry).collect::<Vec<_>>() })
        }
        Op::AddPage {
            expert,
            title,
            kind,
        } => json::page_json(&Transactions::write(db, |tx| {
            pages::add_page(tx, actor, &expert, &title, kind)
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
