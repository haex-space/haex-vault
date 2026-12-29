//! The input a model gives to a knowledge-base action, read into an [`Op`].

use brain_core::claim::Atom;
use brain_core::conflict::Decision;
use brain_core::credibility::Level;
use brain_core::ids::{ClaimId, DisagreementId, QuoteId, SourceId};
use brain_core::intake::Stage;
use brain_kb::read::Query;
use brain_store::wiki_repo::PageKind;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::ops::{Op, Verdict};
use super::{
    ADD_PAGE, ASK, DECIDE, DISAGREEMENTS, KEEP_FULL_COPY, PROPOSALS, PROPOSE, RATE_SOURCE, SEARCH,
    VERIFY, VIEWPOINTS, WHERE_FROM,
};
use crate::chat::tools::native_action::NativeError;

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
    #[serde(default)]
    settled: bool,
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
        DISAGREEMENTS => parse::<DisagreementsInput>(input).map(|i| Op::Disagreements {
            expert: i.expert,
            settled: i.settled,
        }),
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
