//! The sizes and times of the protocol in one place, so that nothing else names them (research
//! R6, contracts/protocol.md). The sizes follow the relays measured in spike S1.

/// The largest serialised envelope before sealing. Doubling it for JSON-string escaping stays
/// below the 12 KiB gift-wrap input measured at 27,841 bytes (research S1).
pub const MAX_EVENT_BYTES: usize = 6 * 1024;
/// The largest recoverable event/result body or list entry, leaving room for its envelope.
pub const MAX_RECOVERY_ITEM_BYTES: usize = 5 * 1024;
/// Maximum page size for list, history and result-history commands.
pub const MAX_PAGE_ITEMS: u32 = 32;
/// The largest output a `result` carries whole; a larger one is fetched as an encrypted file
/// (contracts/protocol.md, "Outputs").
pub const OUTPUT_INLINE_BYTES: usize = 3 * 1024;
/// The largest output the host stores: the chat's limit of a file (`chat/peer/files/crypto.rs`,
/// `MAX_PLAINTEXT`), so that its reader takes every file the host writes.
pub const OUTPUT_MAX_BYTES: usize = 200 * 1024 * 1024;
/// The largest sealed message: the smallest gift wrap a measured relay accepted (research S1),
/// below the chat's own wrap limit (`chat/peer/wrap.rs`).
pub const MAX_SEALED_BYTES: usize = 32 * 1024;
/// The most of a result's text a `step` event carries; the rest is fetched as an output.
pub const STEP_TEXT_BYTES: usize = 2 * 1024;
/// The most of a session's title a `created` event carries; a longer one is cut and marked.
pub const TITLE_MAX_BYTES: usize = 256;
/// The most of a session's branch name a `created` event carries; a longer one is cut and marked.
pub const BRANCH_MAX_BYTES: usize = 256;
/// The most of a request's prompt, and of its options together, a `request` event carries.
pub const REQUEST_PREVIEW_BYTES: usize = 2 * 1024;
/// How many `answer` and `instruction` commands of one session may wait for the agent, the one
/// being delivered included; one more is refused `limitReached` (contracts/protocol.md).
pub const CONTROL_QUEUE_LEN: usize = 32;
/// How many senders that are not on the list get a log row and a `notAllowed` result of their
/// own; the messages of every further one are counted in one shared row (spec FR-009, FR-010).
pub const UNLISTED_SENDERS_MAX: usize = 32;
/// How many `storeUnavailable` refusals the host holds in memory while its store cannot be written;
/// one more gets no result (contracts/protocol.md, "Results").
pub const MAX_HELD_RESULTS: usize = 256;

const MINUTE_MS: i64 = 60 * 1000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// How long events and results are valid at most (ADR 0024: the relay keeps a wrap 30 days).
pub const EVENT_VALIDITY_MS: i64 = 30 * DAY_MS;
/// How long a command on an existing session is valid at most.
pub const COMMAND_VALIDITY_MS: i64 = DAY_MS;
/// The default validity of a `start` command; the person can change it at the host.
pub const DEFAULT_START_VALIDITY_MS: i64 = 10 * MINUTE_MS;
/// How long an output's file stays on the blob server after its first upload attempt
/// (contracts/protocol.md, "Outputs").
pub const FILE_LIFETIME_MS: i64 = DAY_MS;
/// The default tolerance for a difference between two devices' clocks.
pub const DEFAULT_SKEW_TOLERANCE_MS: i64 = 2 * MINUTE_MS;

// A step's text fits in an inline output, an inline output in an event, an event in a sealed
// message: checked when the constants are compiled, so that changing one cannot break the order.
const _: () = {
    assert!(STEP_TEXT_BYTES < OUTPUT_INLINE_BYTES);
    assert!(MAX_RECOVERY_ITEM_BYTES < MAX_EVENT_BYTES);
    // A `request` event holds two previews, and a `created` event two short fields, with room left.
    assert!(2 * REQUEST_PREVIEW_BYTES < MAX_RECOVERY_ITEM_BYTES);
    assert!(4 * TITLE_MAX_BYTES + 4 * BRANCH_MAX_BYTES < MAX_RECOVERY_ITEM_BYTES);
    assert!(OUTPUT_INLINE_BYTES < MAX_EVENT_BYTES);
    // An `output` result carries an inline output in base64.
    assert!(OUTPUT_INLINE_BYTES.div_ceil(3) * 4 < MAX_RECOVERY_ITEM_BYTES);
    assert!(OUTPUT_INLINE_BYTES < OUTPUT_MAX_BYTES);
    assert!(MAX_EVENT_BYTES < MAX_SEALED_BYTES);
};
