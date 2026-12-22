//! The tables of the transcript store (data-model.md). One SQLite file per device, never synced.

/// The version written to `meta` when the store is created. A store of another version is not
/// opened: nothing here migrates yet.
pub const SCHEMA_VERSION: i64 = 5;

/// Creates every table that does not exist. Times are milliseconds since the Unix epoch; keys are
/// the 32 raw bytes of a device public key.
pub const TABLES: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    agent        TEXT NOT NULL,
    project      TEXT NOT NULL,
    branch       TEXT,
    origin       TEXT NOT NULL,
    level        INTEGER NOT NULL,
    state        TEXT NOT NULL,
    state_reason TEXT,
    parent_id    TEXT,
    created_at   INTEGER NOT NULL,
    ended_at     INTEGER
);
CREATE TABLE IF NOT EXISTS events (
    session_id TEXT NOT NULL,
    seq        INTEGER NOT NULL,
    type       TEXT NOT NULL,
    body       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq)
);
CREATE TABLE IF NOT EXISTS event_streams (
    session_id TEXT PRIMARY KEY,
    next_seq   INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS result_streams (
    recipient BLOB PRIMARY KEY,
    next_seq  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS results (
    recipient    BLOB NOT NULL,
    seq          INTEGER NOT NULL,
    command_type TEXT NOT NULL,
    body         TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    PRIMARY KEY (recipient, seq)
);
CREATE TABLE IF NOT EXISTS command_streams (
    session_id TEXT NOT NULL,
    sender     BLOB NOT NULL,
    last_seq   INTEGER NOT NULL,
    PRIMARY KEY (session_id, sender)
);
CREATE TABLE IF NOT EXISTS outputs (
    session_id TEXT NOT NULL,
    output_id  TEXT NOT NULL,
    kind       TEXT NOT NULL,
    data       BLOB NOT NULL,
    cut        INTEGER NOT NULL DEFAULT 0,
    file_key     BLOB,
    file_sha256  TEXT,
    plain_sha256 TEXT,
    file_place   TEXT,
    file_url     TEXT,
    file_since   INTEGER,
    PRIMARY KEY (session_id, output_id)
);
CREATE TABLE IF NOT EXISTS requests (
    session_id    TEXT NOT NULL,
    request_id    TEXT NOT NULL,
    kind          TEXT NOT NULL,
    state         TEXT NOT NULL,
    answered_by   BLOB,
    opened_at     INTEGER NOT NULL,
    closed_at     INTEGER,
    closed_reason TEXT,
    PRIMARY KEY (session_id, request_id)
);
CREATE TABLE IF NOT EXISTS nonces (
    sender     BLOB NOT NULL,
    nonce      TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    replayed   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (sender, nonce)
);
CREATE INDEX IF NOT EXISTS nonces_expires_at ON nonces (expires_at);
CREATE TABLE IF NOT EXISTS outbox (
    session_id  TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    recipient   BLOB NOT NULL,
    sealed      BLOB NOT NULL,
    expires_at  INTEGER NOT NULL,
    attempts    INTEGER NOT NULL DEFAULT 0,
    next_try_at INTEGER NOT NULL,
    PRIMARY KEY (session_id, seq, recipient)
);
CREATE INDEX IF NOT EXISTS outbox_next_try_at ON outbox (next_try_at);
CREATE TABLE IF NOT EXISTS command_log (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         INTEGER NOT NULL,
    sender     BLOB NOT NULL,
    session_id TEXT,
    type       TEXT NOT NULL,
    nonce      TEXT,
    outcome    TEXT NOT NULL,
    reason     TEXT
);
CREATE TABLE IF NOT EXISTS unlisted_senders (
    sender    BLOB PRIMARY KEY,
    first_at  INTEGER NOT NULL,
    last_at   INTEGER NOT NULL,
    last_type TEXT NOT NULL,
    count     INTEGER NOT NULL,
    answered  INTEGER NOT NULL
);
";

/// The tables the data model names, in the order of its table.
pub const TABLE_NAMES: [&str; 13] = [
    "meta",
    "sessions",
    "events",
    "event_streams",
    "result_streams",
    "results",
    "command_streams",
    "outputs",
    "requests",
    "nonces",
    "outbox",
    "command_log",
    "unlisted_senders",
];
