//! The envelope: the plaintext inside the seal, and the typed bodies of the commands
//! (contracts/protocol.md). The sender comes from the seal, never from a field.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::limits::{MAX_EVENT_BYTES, MAX_PAGE_ITEMS};

/// The version of the wire form; a receiver drops an envelope of another version.
pub const VERSION: u32 = 1;

/// A nonce is 128 random bits.
const NONCE_BYTES: usize = 16;

/// 22 characters of base64url without padding that decode to 128 bits.
fn is_nonce(text: &str) -> bool {
    text.len() == 22
        && URL_SAFE_NO_PAD
            .decode(text)
            .is_ok_and(|bytes| bytes.len() == NONCE_BYTES)
}

/// What a message is, as the `type` field names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageType {
    // Commands, controller to host.
    Start,
    List,
    ResultHistory,
    Answer,
    Instruction,
    Interrupt,
    Stop,
    History,
    Output,
    // Events of a session, host to controller.
    Created,
    State,
    Step,
    Request,
    Answered,
    Closed,
    Linked,
    Input,
    // The host's answer to a command.
    Result,
}

/// The three kinds of message, which differ in validity (contracts/protocol.md, "Validity").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Command,
    Event,
    Result,
}

impl MessageType {
    pub const ALL: [MessageType; 18] = [
        Self::Start,
        Self::List,
        Self::ResultHistory,
        Self::Answer,
        Self::Instruction,
        Self::Interrupt,
        Self::Stop,
        Self::History,
        Self::Output,
        Self::Created,
        Self::State,
        Self::Step,
        Self::Request,
        Self::Answered,
        Self::Closed,
        Self::Linked,
        Self::Input,
        Self::Result,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::List => "list",
            Self::ResultHistory => "resultHistory",
            Self::Answer => "answer",
            Self::Instruction => "instruction",
            Self::Interrupt => "interrupt",
            Self::Stop => "stop",
            Self::History => "history",
            Self::Output => "output",
            Self::Created => "created",
            Self::State => "state",
            Self::Step => "step",
            Self::Request => "request",
            Self::Answered => "answered",
            Self::Closed => "closed",
            Self::Linked => "linked",
            Self::Input => "input",
            Self::Result => "result",
        }
    }

    /// The type a `type` field names, or `None` for one this version does not know.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == name)
    }

    pub fn class(self) -> Class {
        match self {
            Self::Start
            | Self::List
            | Self::ResultHistory
            | Self::Answer
            | Self::Instruction
            | Self::Interrupt
            | Self::Stop
            | Self::History
            | Self::Output => Class::Command,
            Self::Created
            | Self::State
            | Self::Step
            | Self::Request
            | Self::Answered
            | Self::Closed
            | Self::Linked
            | Self::Input => Class::Event,
            Self::Result => Class::Result,
        }
    }
}

/// Why a command was refused (contracts/protocol.md, "Reasons").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Malformed,
    ClockSkew,
    Expired,
    ValidityTooLong,
    Replay,
    UnknownSession,
    RangeBeyondLatest,
    NotOpen,
    AlreadyAnswered,
    NotAllowed,
    UnknownProject,
    UnknownAgent,
    StartFieldNotAllowed,
    StoreUnavailable,
    LimitReached,
    BlobUnavailable,
    HostRestarted,
    Outdated,
}

impl Reason {
    pub const ALL: [Reason; 18] = [
        Self::Malformed,
        Self::ClockSkew,
        Self::Expired,
        Self::ValidityTooLong,
        Self::Replay,
        Self::UnknownSession,
        Self::RangeBeyondLatest,
        Self::NotOpen,
        Self::AlreadyAnswered,
        Self::NotAllowed,
        Self::UnknownProject,
        Self::UnknownAgent,
        Self::StartFieldNotAllowed,
        Self::StoreUnavailable,
        Self::LimitReached,
        Self::BlobUnavailable,
        Self::HostRestarted,
        Self::Outdated,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::ClockSkew => "clockSkew",
            Self::Expired => "expired",
            Self::ValidityTooLong => "validityTooLong",
            Self::Replay => "replay",
            Self::UnknownSession => "unknownSession",
            Self::RangeBeyondLatest => "rangeBeyondLatest",
            Self::NotOpen => "notOpen",
            Self::AlreadyAnswered => "alreadyAnswered",
            Self::NotAllowed => "notAllowed",
            Self::UnknownProject => "unknownProject",
            Self::UnknownAgent => "unknownAgent",
            Self::StoreUnavailable => "storeUnavailable",
            Self::LimitReached => "limitReached",
            Self::StartFieldNotAllowed => "startFieldNotAllowed",
            Self::BlobUnavailable => "blobUnavailable",
            Self::HostRestarted => "hostRestarted",
            Self::Outdated => "outdated",
        }
    }
}

/// The outcome in a `result`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Accepted,
    Refused,
}

/// Why an envelope is dropped without an answer: the intake logs it and goes on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("the envelope is larger than the protocol limit")]
    TooLarge,
    #[error("the envelope is not JSON")]
    NotJson,
    #[error("the envelope has an unknown version")]
    UnknownVersion,
    #[error("the field `{0}` is missing or not valid")]
    Invalid(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub enum EncodeError {
    #[error("could not serialize the envelope: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the envelope is larger than the protocol limit")]
    TooLarge,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    pub v: u32,
    /// The session id, or `None` for the control stream.
    pub session: Option<String>,
    /// The number in the sender's stream, from 1.
    pub seq: u64,
    /// The `type` field; [`Envelope::message_type`] tells whether this version knows it.
    #[serde(rename = "type")]
    pub kind: String,
    /// 128 random bits, base64url without padding.
    pub nonce: String,
    #[serde(rename = "issuedAt")]
    pub issued_at: i64,
    #[serde(rename = "expiresAt")]
    pub expires_at: i64,
    pub body: Value,
}

impl Envelope {
    pub fn new(
        session: Option<&str>,
        seq: u64,
        kind: MessageType,
        issued_at: i64,
        expires_at: i64,
        body: Value,
    ) -> Self {
        Self {
            v: VERSION,
            session: session.map(str::to_owned),
            seq,
            kind: kind.as_str().to_owned(),
            nonce: Self::fresh_nonce(),
            issued_at,
            expires_at,
            body,
        }
    }

    /// 128 random bits as 22 characters of base64url without padding.
    pub fn fresh_nonce() -> String {
        let mut bytes = [0u8; NONCE_BYTES];
        getrandom::fill(&mut bytes).expect("the operating system's random source is available");
        URL_SAFE_NO_PAD.encode(bytes)
    }

    pub fn message_type(&self) -> Option<MessageType> {
        MessageType::parse(&self.kind)
    }

    /// How long the sender made the message valid, in milliseconds.
    pub fn validity_ms(&self) -> i64 {
        self.expires_at.saturating_sub(self.issued_at)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, EncodeError> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() > MAX_EVENT_BYTES {
            return Err(EncodeError::TooLarge);
        }
        Ok(bytes)
    }

    /// Reads an envelope. The version is checked before anything else, so a future version whose
    /// other fields look different is still told apart from garbage.
    pub fn parse(bytes: &[u8]) -> Result<Self, ParseError> {
        if bytes.len() > MAX_EVENT_BYTES {
            return Err(ParseError::TooLarge);
        }
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) else {
            return Err(ParseError::NotJson);
        };
        if map.get("v").and_then(Value::as_u64) != Some(u64::from(VERSION)) {
            return Err(ParseError::UnknownVersion);
        }
        let session = match map.get("session") {
            Some(Value::Null) => None,
            Some(Value::String(id)) => Some(id.clone()),
            _ => return Err(ParseError::Invalid("session")),
        };
        let seq = map
            .get("seq")
            .and_then(Value::as_u64)
            .filter(|n| *n >= 1)
            .ok_or(ParseError::Invalid("seq"))?;
        let kind = map
            .get("type")
            .and_then(Value::as_str)
            .ok_or(ParseError::Invalid("type"))?
            .to_owned();
        let nonce = map
            .get("nonce")
            .and_then(Value::as_str)
            .filter(|n| is_nonce(n))
            .ok_or(ParseError::Invalid("nonce"))?
            .to_owned();
        let issued_at = map
            .get("issuedAt")
            .and_then(Value::as_i64)
            .ok_or(ParseError::Invalid("issuedAt"))?;
        let expires_at = map
            .get("expiresAt")
            .and_then(Value::as_i64)
            .ok_or(ParseError::Invalid("expiresAt"))?;
        let body = map
            .get("body")
            .cloned()
            .ok_or(ParseError::Invalid("body"))?;
        Ok(Self {
            v: VERSION,
            session,
            seq,
            kind,
            nonce,
            issued_at,
            expires_at,
            body,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartBody {
    pub project: String,
    pub agent: String,
    pub prompt: String,
    pub worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListBody {
    #[serde(default)]
    pub after: Option<String>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultHistoryBody {
    pub after: u64,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnswerBody {
    pub request_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstructionBody {
    pub text: String,
    /// The number of the last event of the session the sender knew (amendment 2026-12-22).
    pub basis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryBody {
    pub after: u64,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputBody {
    pub output_id: String,
}

/// A command with its body checked. A field the contract does not name is ignored, not passed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Start(StartBody),
    List(ListBody),
    ResultHistory(ResultHistoryBody),
    Answer(AnswerBody),
    Instruction(InstructionBody),
    Interrupt,
    Stop,
    History(HistoryBody),
    Output(OutputBody),
}

impl Command {
    /// The command a message of `kind` with this body is, or `Malformed` when `kind` is no command
    /// or the body does not fit it.
    pub fn parse(kind: MessageType, body: &Value) -> Result<Self, Reason> {
        fn read<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, Reason> {
            serde_json::from_value(body.clone()).map_err(|_| Reason::Malformed)
        }
        if kind.class() != Class::Command || !body.is_object() {
            return Err(Reason::Malformed);
        }
        if kind == MessageType::Start
            && [
                "path",
                "cwd",
                "workingDirectory",
                "projectPath",
                "projectDir",
                "command",
                "commandLine",
                "command_line",
                "cmd",
                "argv",
            ]
            .iter()
            .any(|field| body.get(field).is_some())
        {
            return Err(Reason::StartFieldNotAllowed);
        }
        Ok(match kind {
            MessageType::Start => Self::Start(read(body)?),
            MessageType::List => {
                let parsed: ListBody = read(body)?;
                if !(1..=MAX_PAGE_ITEMS).contains(&parsed.limit) {
                    return Err(Reason::Malformed);
                }
                Self::List(parsed)
            }
            MessageType::ResultHistory => {
                let parsed: ResultHistoryBody = read(body)?;
                if !(2..=MAX_PAGE_ITEMS).contains(&parsed.limit) {
                    return Err(Reason::Malformed);
                }
                Self::ResultHistory(parsed)
            }
            MessageType::Answer => Self::Answer(read(body)?),
            MessageType::Instruction => Self::Instruction(read(body)?),
            MessageType::Interrupt => Self::Interrupt,
            MessageType::Stop => Self::Stop,
            MessageType::History => Self::History(read(body)?),
            MessageType::Output => Self::Output(read(body)?),
            _ => return Err(Reason::Malformed),
        })
    }
}

#[cfg(test)]
#[path = "envelope_tests.rs"]
mod tests;
