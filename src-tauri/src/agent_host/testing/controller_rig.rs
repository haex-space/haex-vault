//! The controller side of the test rig (T032): a controller that subscribes to the relay, keeps a
//! [`View`], sends commands through the relay and repairs what it is missing. The comparison with
//! `list`, run on (re)connect, every 30 seconds while connected and after each gap, is what finds a
//! lost final event, which no later sequence number would reveal.

use std::collections::{BTreeMap, HashMap};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};

use super::harness::HostHarness;
use super::test_seal::TestSeal;
use crate::agent_host::controller::view::{Apply, Item, View};
use crate::agent_host::protocol::envelope::{Class, Envelope, MessageType};
use crate::agent_host::protocol::limits::MAX_PAGE_ITEMS;
use crate::agent_host::protocol::relay::{Relay, RelayError, Subscription};
use crate::agent_host::protocol::seal::{PeerKey, Seal};

/// How often a connected controller compares its view with the host's `list`.
pub(crate) const RECONCILE_EVERY_MS: i64 = 30_000;

/// A gap the view found: in a session's events, or (`None`) in the control stream; the missing
/// numbers `from` to `to`, inclusive.
pub(crate) type Gap = (Option<String>, u64, u64);

pub(crate) struct ControllerRig {
    key: PeerKey,
    seal: TestSeal,
    subscription: Option<Subscription>,
    pub(crate) view: View,
    /// The body of the result to each command, by the nonce of the command.
    answers: HashMap<String, Value>,
    /// The latest sequence of each session, as the host's last `list` said.
    pub(crate) latest: BTreeMap<String, u64>,
    /// The time of the last comparison.
    last_reconcile_ms: Option<i64>,
    /// The session of each `history` command sent, by nonce: its result does not name it.
    history_sessions: HashMap<String, String>,
    /// The number the next command of this controller gets in its own stream.
    next_command_seq: u64,
    /// Gaps found and not yet repaired.
    gaps: Vec<Gap>,
    /// When each result was issued and when it expires, by the nonce of its command.
    result_times: HashMap<String, (i64, i64)>,
}

impl ControllerRig {
    /// The rig of controller number `index` of the host harness (not yet connected).
    pub(crate) fn new(host: &HostHarness, index: usize) -> Self {
        let key = host.controllers[index].key;
        Self {
            key,
            seal: TestSeal::new(key),
            subscription: None,
            view: View::default(),
            answers: HashMap::new(),
            latest: BTreeMap::new(),
            last_reconcile_ms: None,
            history_sessions: HashMap::new(),
            next_command_seq: 1,
            gaps: Vec::new(),
            result_times: HashMap::new(),
        }
    }

    /// The gaps the view found and the controller has not repaired yet.
    pub(crate) fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// `(issued_at, expires_at)` of the result to the command with this nonce.
    pub(crate) fn result_times(&self, nonce: &str) -> Option<(i64, i64)> {
        self.result_times.get(nonce).copied()
    }

    pub(crate) fn key(&self) -> PeerKey {
        self.key
    }

    /// Subscribes to the relay for everything stored since `since_ms` and what arrives.
    pub(crate) async fn connect(
        &mut self,
        host: &HostHarness,
        since_ms: i64,
    ) -> Result<(), RelayError> {
        self.subscribe(host, since_ms).await?;
        self.reconcile(host).await;
        Ok(())
    }

    /// Subscribes without the initial comparison. Tests use this when they need to construct a
    /// particular relay history before asking the controller to reconcile it.
    pub(crate) async fn subscribe(
        &mut self,
        host: &HostHarness,
        since_ms: i64,
    ) -> Result<(), RelayError> {
        self.subscription = Some(host.relay.subscribe(&self.key, since_ms).await?);
        Ok(())
    }

    /// Stops reading; what the host publishes meanwhile is kept by the relay.
    pub(crate) fn disconnect(&mut self) {
        self.subscription = None;
    }

    /// Takes in everything that has arrived and remembers the gaps it shows; how many messages.
    pub(crate) fn pump(&mut self) -> usize {
        let mut taken = 0;
        while let Some(delivered) = self.subscription.as_mut().and_then(Subscription::try_next) {
            taken += 1;
            let Ok(opened) = self.seal.open(&delivered.sealed) else {
                continue;
            };
            let Ok(envelope) = Envelope::parse(&opened.plaintext) else {
                continue;
            };
            match envelope.message_type().map(MessageType::class) {
                Some(Class::Event) => {
                    let session = envelope
                        .session
                        .clone()
                        .expect("an event names its session");
                    let item = Item {
                        seq: envelope.seq,
                        kind: envelope.kind.clone(),
                        body: envelope.body.clone(),
                    };
                    self.apply_event(&session, item);
                }
                Some(Class::Result) => self.take_result(&envelope),
                _ => {}
            }
        }
        taken
    }

    fn apply_event(&mut self, session: &str, item: Item) {
        if let Apply::Gap { from, to } = self.view.apply_event(session, item) {
            self.gaps.push((Some(session.to_owned()), from, to));
        }
    }

    fn apply_result(&mut self, item: Item) {
        if let Apply::Gap { from, to } = self.view.apply_result(item) {
            self.gaps.push((None, from, to));
        }
    }

    fn take_result(&mut self, envelope: &Envelope) {
        let nonce = envelope.body.get("of").and_then(Value::as_str);
        if let Some(nonce) = nonce {
            self.answers.insert(nonce.to_owned(), envelope.body.clone());
            self.result_times
                .insert(nonce.to_owned(), (envelope.issued_at, envelope.expires_at));
        }
        self.apply_result(Item {
            seq: envelope.seq,
            kind: "result".to_owned(),
            body: envelope.body.clone(),
        });
        // A `history` result carries events by their own numbers: they apply like live ones.
        let session = nonce.and_then(|nonce| self.history_sessions.get(nonce).cloned());
        let events = envelope
            .body
            .pointer("/data/events")
            .and_then(Value::as_array);
        if let (Some(events), Some(session)) = (events, session) {
            for event in events {
                self.apply_event(
                    &session,
                    Item {
                        seq: event["seq"].as_u64().expect("an event has a number"),
                        kind: event["type"].as_str().unwrap_or_default().to_owned(),
                        body: event["body"].clone(),
                    },
                );
            }
        }
        // A `resultHistory` result carries results by their original numbers.
        let results = envelope
            .body
            .pointer("/data/results")
            .and_then(Value::as_array);
        for result in results.into_iter().flatten() {
            if let Some(nonce) = result["body"].get("of").and_then(Value::as_str) {
                self.answers
                    .insert(nonce.to_owned(), result["body"].clone());
            }
            self.apply_result(Item {
                seq: result["seq"].as_u64().expect("a result has a number"),
                kind: result["type"].as_str().unwrap_or_default().to_owned(),
                body: result["body"].clone(),
            });
        }
    }

    /// Seals a command to the host and gives it to the relay; the nonce that names its result.
    pub(crate) async fn send(
        &mut self,
        host: &HostHarness,
        kind: MessageType,
        session: Option<&str>,
        body: Value,
    ) -> Result<String, RelayError> {
        let mut envelope = host.command(kind, session, body);
        envelope.seq = self.next_command_seq;
        self.next_command_seq += 1;
        let sealed = self
            .seal
            .seal(
                &host.host_key,
                &envelope.to_bytes().expect("the envelope fits"),
                host.clock.now(),
            )
            .expect("the seal fits");
        host.relay.publish(&host.host_key, sealed).await?;
        if let (MessageType::History, Some(session)) = (kind, session) {
            self.history_sessions
                .insert(envelope.nonce.clone(), session.to_owned());
        }
        Ok(envelope.nonce)
    }

    /// The body of the result to the command with this nonce, once it has arrived.
    pub(crate) fn answer(&self, nonce: &str) -> Option<&Value> {
        self.answers.get(nonce)
    }

    /// Fetches the whole of a shortened request with one `output`, opens it inline or as a file,
    /// and gives it to the view; whether the view has all of the request afterwards.
    pub(crate) async fn fetch_request(
        &mut self,
        host: &HostHarness,
        session: &str,
        request_id: &str,
    ) -> bool {
        let Some(event) = self.view.request(session, request_id) else {
            return false;
        };
        let Some(output_id) = event.body["outputId"].as_str().map(str::to_owned) else {
            return self.view.whole_request(session, request_id).is_some();
        };
        let body = json!({ "outputId": output_id });
        let Ok(nonce) = self
            .send(host, MessageType::Output, Some(session), body)
            .await
        else {
            return false;
        };
        // A file is uploaded first: its result follows when the upload ended.
        for _ in 0..3 {
            self.exchange(host).await;
            if self.answers.contains_key(&nonce) {
                break;
            }
            host.settle().await;
        }
        let Some(bytes) = self
            .answers
            .get(&nonce)
            .and_then(|answer| open_output(host, &answer["data"]))
        else {
            return false;
        };
        match serde_json::from_slice(&bytes) {
            Ok(whole) => self.view.take_whole_request(session, whole),
            Err(_) => false,
        }
    }

    /// Moves everything until it rests: the host's outbox and commands, then what reached this
    /// controller.
    pub(crate) async fn exchange(&mut self, host: &HostHarness) {
        self.exchange_raw(host).await;
        self.tick(host).await;
    }

    async fn exchange_raw(&mut self, host: &HostHarness) {
        for _ in 0..50 {
            host.deliver().await;
            if self.pump() == 0 && host.outbox_idle() {
                return;
            }
        }
    }

    /// One comparison with the host. It pages through `list`, remembers each session's latest
    /// sequence, asks `history` for what a session lacks and for each gap it saw (and
    /// `resultHistory` for a gap in the control stream), and repeats until a round asks for
    /// nothing. Returns how many commands it sent.
    pub(crate) async fn reconcile(&mut self, host: &HostHarness) -> usize {
        self.last_reconcile_ms = Some(host.clock.now());
        let mut sent = 0;
        // Enough rounds for SC-002: 10,000 events at 32 a page.
        for _ in 0..1_000 {
            let listed = self.list_all(host).await;
            let mut asked = 0;
            for (session, latest) in self.latest.clone() {
                let have = self.view.last_applied(&session);
                if have < latest {
                    asked += self.ask_history(host, &session, have).await;
                }
            }
            self.exchange_raw(host).await;
            for (session, from, _to) in std::mem::take(&mut self.gaps) {
                asked += match session {
                    Some(session) => self.ask_history(host, &session, from - 1).await,
                    None => {
                        let body = json!({ "after": from - 1, "limit": MAX_PAGE_ITEMS });
                        usize::from(
                            self.send(host, MessageType::ResultHistory, None, body)
                                .await
                                .is_ok(),
                        )
                    }
                };
            }
            self.exchange_raw(host).await;
            // The `list` commands themselves are not a reason to go on.
            sent += listed + asked;
            if asked == 0 && self.gaps.is_empty() {
                break;
            }
        }
        sent
    }

    async fn ask_history(&mut self, host: &HostHarness, session: &str, after: u64) -> usize {
        let body = json!({ "after": after, "limit": MAX_PAGE_ITEMS });
        usize::from(
            self.send(host, MessageType::History, Some(session), body)
                .await
                .is_ok(),
        )
    }

    /// Pages through every `list` result and records the latest sequence of each session; the
    /// number of `list` commands sent.
    async fn list_all(&mut self, host: &HostHarness) -> usize {
        let mut sent = 0;
        let mut after: Option<String> = None;
        loop {
            let body = json!({ "after": after, "limit": MAX_PAGE_ITEMS });
            let Ok(nonce) = self.send(host, MessageType::List, None, body).await else {
                break;
            };
            sent += 1;
            self.exchange_raw(host).await;
            let Some(answer) = self.answers.get(&nonce) else {
                // The command or its result was lost: the next comparison asks again.
                break;
            };
            let sessions = answer
                .pointer("/data/sessions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for session in sessions {
                let id = session["id"]
                    .as_str()
                    .expect("a session has an id")
                    .to_owned();
                let latest = session["latestSeq"].as_u64().expect("a latest number");
                self.latest.insert(id, latest);
            }
            match answer.pointer("/data/nextCursor").and_then(Value::as_str) {
                Some(cursor) => after = Some(cursor.to_owned()),
                None => break,
            }
        }
        sent
    }

    /// Whether the 30 seconds since the last comparison have passed.
    pub(crate) fn reconcile_due(&self, host: &HostHarness) -> bool {
        self.last_reconcile_ms
            .is_none_or(|at| host.clock.now() - at >= RECONCILE_EVERY_MS)
    }

    /// Compares when the 30 seconds have passed; the test calls it after it moved the clock.
    pub(crate) async fn tick(&mut self, host: &HostHarness) {
        if self.subscription.is_some() && (!self.gaps.is_empty() || self.reconcile_due(host)) {
            self.reconcile(host).await;
        }
    }
}

/// The bytes of an `output` result's `data`: inline, or the file from the rig's blob server,
/// decrypted and checked with the chat's own reader (contracts/protocol.md, "Outputs").
pub(crate) fn open_output(host: &HostHarness, data: &Value) -> Option<Vec<u8>> {
    if let Some(text) = data["bytes"].as_str() {
        return STANDARD.decode(text).ok();
    }
    let file = &data["file"];
    let ciphertext = host.blob_server.download(file["url"].as_str()?)?;
    if crate::chat::peer::files::crypto::sha256_hex(&ciphertext) != file["sha256"].as_str()? {
        return None;
    }
    let key: [u8; 32] = from_hex(file["key"].as_str()?)?.try_into().ok()?;
    crate::chat::peer::files::crypto::decrypt(&key, &ciphertext, data["sha256"].as_str()?).ok()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}
