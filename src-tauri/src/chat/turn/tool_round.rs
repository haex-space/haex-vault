//! One tool round: the sub-flow a step triggers when its response asked
//! for tool calls — plan, execute, persist, feed back into the request.
//!
//! Split out of `chat/turn.rs` (2026-09-16); see
//! `docs/plans/2026-09-16-turn-module-split-design.md`.

use tokio_util::sync::CancellationToken;

use uuid::Uuid;

use super::call_source::CallSource;
use crate::adapters::types::{ChatMessage as LlmMessage, ChatRole, ToolCall as LlmToolCall};
use crate::chat::events::{
    strip_leaked_tool_call_markup, ToolCallEvent, ToolResultEvent, EVENT_CHAT_TOOL_CALL,
    EVENT_CHAT_TOOL_RESULT,
};
use crate::chat::session::ChatState;
use crate::chat::tools::agent_task::{within, AgentTask};
use crate::chat::tools::offer::{found_tools, page_tools_after, widen_offer, with_search};
use crate::chat::tools::turn_model;
use crate::chat::tools::{ApprovalDecision, ToolResult as ToolExecResult};
use crate::locks::lock_or_recover;
use crate::storage::chat_messages::{ChatMessage, FinishReason, MessageRole};

use super::images;
use super::persist::{empty_tool_message, persist_message, persist_tool_pair};
use super::plan_calls::{denied_answer, ToolPlan};
use super::step::StepResult;
use super::TurnRunner;

/// Cap on the number of tool-calling rounds within one turn
/// (spec.md FR-016); the default, which the vault setting `chat.maxToolRounds` replaces
/// (`round_limit`). A "round" is one step whose response contained at
/// least one tool call. Reaching the cap gives the turn one last step that answers
/// ([`TurnRunner::wrap_up`]) and ends it with `FinishReason::ToolLimitReached`.
// ponytail: 8 was too few — a browser task (open, read, scroll, click, fill, check) or a research
// question uses that on its own, with strong models too (operator 2026-11-11). A turn that grows long
// is kept inside the context by fitting and compaction (spec 086), so the cap only has to stop a loop.
pub const MAX_TOOL_ROUNDS: usize = 30;

/// What the model is told at the round cap, as the last message of the request. English like the
/// rest of the system prompt; the system prompt already has the reply follow the interface language.
const WRAP_UP_INSTRUCTION: &str = "You have used all the tool rounds allowed for this answer, so any tool call from now on is not run. Do not call a tool. Answer now with what you have: say what you found out, what you did not manage to do, and what the user can ask to continue.";

/// One executed call: the request, its result, and where its tool came from, recorded on the
/// persisted row.
pub(super) type ExecutedCall = (LlmToolCall, ToolExecResult, CallSource);

/// What the turn loop should do after a round.
pub(super) enum RoundOutcome {
    /// Issue another step.
    Continue,
    /// The turn is over and its terminal events have already been
    /// emitted — cancellation or a persistence failure.
    Ended,
    /// The round cap is reached: one last step without tools gives the answer
    /// ([`TurnRunner::wrap_up`]).
    WrapUp,
}

impl TurnRunner<'_> {
    /// Runs one tool round to completion.
    pub(super) async fn tool_round(&mut self, step: StepResult) -> RoundOutcome {
        if self.persist_interim_text(step.assembled).await.is_err() {
            return RoundOutcome::Ended;
        }

        // Cancellation may already have fired between this step's
        // `Done`/`ToolCalls` frame and here (e.g. a stray abort that
        // raced the previous step's own completion) — checked before
        // minting any new approval wait so a freshly-inserted sender
        // never sits in `pending_tool_approvals` forever, unreachable
        // by the one-time drain in `abort_turn` (T032/FR-011).
        if self.cancel.is_cancelled() {
            self.end_cancelled().await;
            return RoundOutcome::Ended;
        }

        let plans = self.plan_calls(step.tool_calls).await;
        let task = AgentTask::of_turn(&self.assistant_message_id.to_string(), self.session);
        // A model with a small context gets results that fit it (a browser page reads less).
        let mut executed = crate::chat::tools::context_budget::within(
            self.session.adapter.context_limit(),
            within(
                task.clone(),
                turn_model::within(
                    self.session,
                    &self.request.model_id,
                    Self::execute_plans(
                        self.chat_state,
                        self.db,
                        self.session,
                        &self.cancel,
                        plans,
                    ),
                ),
            ),
        )
        .await;
        within(task, self.resolve_choices(&mut executed)).await;

        // Aborted mid-round (either an in-flight `execute()` was cut
        // short, or a pending approval's sender was dropped): none of
        // this round's rows are persisted, matching the invariant that
        // an interrupted round leaves no trace (data-model.md). The
        // turn ends here — no further step is issued (FR-011/T033).
        if self.cancel.is_cancelled() {
            self.end_cancelled().await;
            return RoundOutcome::Ended;
        }

        // Mark first so a persisted result cannot be replayed in a later turn without the mark.
        if let Err(reason) = self.mark_foreign(&executed).await {
            self.fail(reason.to_string());
            return RoundOutcome::Ended;
        }
        if self.persist_round(&executed).await.is_err() {
            return RoundOutcome::Ended;
        }
        self.append_round_to_request(&executed);
        self.gate_offer().await;

        self.rounds_used += 1;
        if self.rounds_used >= super::round_limit::tool_rounds(self.db).await {
            // The wrap-up step takes no message (spec 072 FR-096): what waits becomes the next turn.
            self.close_inbox();
            return RoundOutcome::WrapUp;
        }

        // The injection point (spec 072 FR-096): the round is stored and in the request, the next
        // model call has not started. A message the person sent meanwhile joins the turn here.
        if self.inject_pending().await.is_err() {
            return RoundOutcome::Ended;
        }

        // The next round's stream is started by `run_step` itself at the
        // top of the loop — including its own retry-on-transient-failure
        // handling (T037).
        RoundOutcome::Continue
    }

    /// Marks the conversation once a call that ran brought foreign content (spec 097 research R6).
    async fn mark_foreign(&mut self, executed: &[ExecutedCall]) -> crate::error::Result<()> {
        let foreign = executed.iter().any(|(call, result, source)| {
            source.ran
                && crate::agent_memory::foreign::is_foreign(
                    source.source,
                    source.scope.as_deref(),
                    &call.name,
                    source.contact_share,
                    &result.content,
                )
        });
        if self.saw_foreign || !foreign {
            return Ok(());
        }
        let (thread, now) = (
            self.thread_id,
            crate::passwords::clock::unix_millis(std::time::SystemTime::now()),
        );
        self.db
            .write(move |tx| crate::storage::chat_threads::mark_foreign_once(tx, thread, now))
            .await?;
        self.saw_foreign = true;
        Ok(())
    }

    /// Any text the model emitted before its tool use becomes its own
    /// interim assistant row (data-model.md's `assistant(*)` — optional,
    /// only present when the step actually produced text first).
    ///
    /// Strips first: a reasoning-capable local model can leak its raw
    /// `<tool_call>` tag into this text (see
    /// `strip_leaked_tool_call_markup`) — left in, that markup would
    /// otherwise be persisted and shown as if it were the model's own
    /// reply.
    async fn persist_interim_text(&mut self, assembled: String) -> Result<(), ()> {
        let assembled = strip_leaked_tool_call_markup(&assembled);
        if assembled.trim().is_empty() {
            return Ok(());
        }
        let interim_id = Uuid::new_v4();
        let msg = ChatMessage {
            role: MessageRole::Assistant,
            content: assembled.clone(),
            provider_id: self.session.provider_id,
            model_id: Some(self.session.model_id.clone()),
            ..empty_tool_message(interim_id, self.thread_id, Some(self.parent_id))
        };
        if let Err(reason) = persist_message(self.db, msg).await {
            self.fail(reason);
            return Err(());
        }
        self.parent_id = interim_id;
        self.request.messages.push(LlmMessage {
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            content: assembled,
        });
        Ok(())
    }

    /// Waits out every `Ask` and runs every approved call concurrently.
    ///
    /// Takes its collaborators explicitly instead of `&self`: holding a
    /// shared `&TurnRunner` across an await would require `TurnRunner:
    /// Sync`, which the `&mut dyn FnMut` event sink cannot satisfy.
    async fn execute_plans(
        chat_state: &ChatState,
        db: &crate::vault_gate::VaultDb,
        session: &crate::chat::session::ActiveSession,
        cancel: &CancellationToken,
        plans: Vec<(LlmToolCall, ToolPlan)>,
    ) -> Vec<ExecutedCall> {
        futures::future::join_all(plans.into_iter().map(|(call, plan)| {
            let cancel = cancel.clone();
            async move {
                match plan {
                    ToolPlan::Allow(tool) => {
                        let mut source = CallSource::of(tool.as_ref());
                        let catalog = source.source
                            == crate::chat::tools::action_tool::ACTION_SOURCE
                            && call.name
                                == crate::chat::tools::find_actions::FIND_ACTIONS_TOOL_NAME;
                        let work = source.run(tool.as_ref(), call.input.clone(), cancel);
                        let result = if catalog {
                            let rights =
                                crate::chat::tools::profile_gate::rights_of_session(db, session)
                                    .await;
                            crate::agent_memory::gate::CATALOG_LEVEL
                                .scope(rights.memory, work)
                                .await
                        } else {
                            work.await
                        };
                        (call, result, source)
                    }
                    ToolPlan::Ask {
                        tool,
                        rx,
                        request_id,
                        memory_page,
                    } => {
                        // `abort_turn` drops every pending sender
                        // (T032), so a dropped-without-answer `rx`
                        // below always means cancellation, never a
                        // silent auto-decision (FR-005).
                        let tool_cancel = cancel.clone();
                        let decision = tokio::select! {
                            biased;
                            _ = cancel.cancelled() => Err(()),
                            decision = rx => decision.map_err(|_| ()),
                        };
                        match decision {
                            Ok(ApprovalDecision::Allow) => {
                                let rights = crate::chat::tools::profile_gate::rights_of_session(
                                    db, session,
                                )
                                .await;
                                let mut source = CallSource::of(tool.as_ref());
                                let result = match crate::chat::tools::profile_gate::permits(
                                    &rights,
                                    tool.as_ref(),
                                ) {
                                    Ok(()) => {
                                        let work = source.run(
                                            tool.as_ref(),
                                            call.input.clone(),
                                            tool_cancel,
                                        );
                                        match memory_page {
                                            Some(page) => {
                                                crate::agent_memory::gate::APPROVED_PAGE
                                                    .scope(*page, work)
                                                    .await
                                            }
                                            None => {
                                                crate::agent_memory::gate::CATALOG_LEVEL
                                                    .scope(rights.memory, work)
                                                    .await
                                            }
                                        }
                                    }
                                    Err(missing) => ToolExecResult::error(
                                        crate::chat::tools::profile_gate::refusal(&missing),
                                    ),
                                };
                                (call, result, source)
                            }
                            Ok(ApprovalDecision::Deny) => {
                                let source = CallSource::of(tool.as_ref());
                                (call, ToolExecResult::error(denied_answer()), source)
                            }
                            Err(_) => {
                                let mut pending =
                                    lock_or_recover(&chat_state.pending_tool_approvals);
                                lock_or_recover(&chat_state.cancelled_tool_approvals)
                                    .insert(request_id);
                                pending.remove(&request_id);
                                (
                                    call,
                                    ToolExecResult::error("tool_call_cancelled"),
                                    CallSource::of(tool.as_ref()),
                                )
                            }
                        }
                    }
                    ToolPlan::Deny(tool) => (
                        call,
                        // Fixed, non-localized marker — the frontend
                        // translates it (CONTEXT.md i18n boundary),
                        // same convention as `LoadPhase` above.
                        ToolExecResult::error("blocked_by_plan_mode"),
                        CallSource::of(tool.as_ref()),
                    ),
                    ToolPlan::TurnedAway(tool, answer) => {
                        // Refused before the dialog: it neither runs nor asks the user.
                        let source = CallSource::of(tool.as_ref());
                        (call, ToolExecResult::error(answer), source)
                    }
                    ToolPlan::Unknown(answer) => {
                        // The model named a tool no longer in the registry (e.g. its MCP
                        // server disconnected mid-conversation, spec.md Edge Cases) or one
                        // that never existed.
                        (call, ToolExecResult::error(answer), CallSource::unknown())
                    }
                }
            }
        }))
        .await
    }

    /// Writes this round's call/result row pair per executed call and
    /// emits the matching events.
    async fn persist_round(&mut self, executed: &[ExecutedCall]) -> Result<(), ()> {
        self.bump_created_at();
        let shown = images::shows_images(&self.request);
        for (call, result, source) in executed {
            let tool_call_row_id = Uuid::new_v4();
            let input_json =
                serde_json::to_string(&call.input).unwrap_or_else(|_| "{}".to_string());
            let call_msg = ChatMessage {
                role: MessageRole::ToolCall,
                provider_id: self.session.provider_id,
                model_id: Some(self.session.model_id.clone()),
                tool_name: Some(call.name.clone()),
                tool_call_id: Some(call.id.clone()),
                tool_input: Some(input_json),
                tool_source: Some(source.source.to_string()),
                tool_origin: source.origin_json(),
                created_at: self.next_created_at,
                ..empty_tool_message(tool_call_row_id, self.thread_id, Some(self.parent_id))
            };
            self.next_created_at = self.next_created_at.saturating_add(1);
            let tool_result_row_id = Uuid::new_v4();
            let result_msg = ChatMessage {
                role: MessageRole::ToolResult,
                content: images::kept(result, shown),
                provider_id: self.session.provider_id,
                model_id: Some(self.session.model_id.clone()),
                tool_call_id: Some(call.id.clone()),
                tool_is_error: Some(result.is_error),
                created_at: self.next_created_at,
                ..empty_tool_message(tool_result_row_id, self.thread_id, Some(tool_call_row_id))
            };
            self.next_created_at = self.next_created_at.saturating_add(1);
            if let Err(reason) = persist_tool_pair(self.db, call_msg, result_msg).await {
                self.fail(reason);
                return Err(());
            }
            self.parent_id = tool_result_row_id;
            self.emit_event(
                EVENT_CHAT_TOOL_CALL,
                ToolCallEvent {
                    message_id: tool_call_row_id,
                    thread_id: self.thread_id,
                    tool_name: call.name.clone(),
                    tool_input: call.input.clone(),
                    tool_source: source.source.to_string(),
                    tool_origin: source.origin.clone(),
                },
            );
            self.emit_event(
                EVENT_CHAT_TOOL_RESULT,
                ToolResultEvent {
                    message_id: tool_result_row_id,
                    thread_id: self.thread_id,
                    tool_call_id: call.id.clone(),
                    content: images::kept(result, shown),
                    is_error: result.is_error,
                },
            );
        }
        Ok(())
    }

    /// Appends this round to the request, grouped by role in two passes
    /// (not interleaved): both adapters' wire-format builders only merge
    /// strictly consecutive same-role rows into one message, so a round
    /// with several tool calls must land as one assistant tool-use
    /// message followed by one tool-result message, not call/result pairs
    /// per call.
    fn append_round_to_request(&mut self, executed: &[ExecutedCall]) {
        // The last successful search of the round decides what the next step offers.
        let search_result = executed
            .iter()
            .rev()
            .find(|(call, result, _)| {
                call.name == crate::chat::tools::offer::FIND_ACTIONS_TOOL_NAME && !result.is_error
            })
            .and_then(|(_, result, _)| found_tools(&result.content));
        let appended = self.request.messages.len();
        for (call, _, _) in executed {
            self.request.messages.push(LlmMessage {
                role: ChatRole::ToolCall {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    input: call.input.clone(),
                },
                attachments: Vec::new(),
                content: String::new(),
            });
        }
        let shown = images::shows_images(&self.request);
        for (call, result, _) in executed {
            let (content, attachments) = images::sent(result, shown);
            self.request.messages.push(LlmMessage {
                role: ChatRole::ToolResult {
                    call_id: call.id.clone(),
                    content,
                    is_error: result.is_error,
                },
                attachments,
                content: String::new(),
            });
        }
        self.seen.extend(&self.request.messages[appended..]);
        self.kept_tools
            .extend(executed.iter().map(|(call, _, _)| call.name.clone()));
        let registry = lock_or_recover(&self.chat_state.tool_registry);
        // A page that is open can be worked on: the tools for that need no search.
        let called: Vec<(&str, bool)> = executed
            .iter()
            .map(|(call, result, _)| (call.name.as_str(), result.is_error))
            .collect();
        let page_tools = page_tools_after(&registry, &mut self.request.tools, &called);
        self.kept_tools.extend(page_tools);
        // After the page tools: the search comes on top of their budget.
        if with_search(&registry, &mut self.request.tools) {
            self.use_search_prompt();
        }
        if let Some(found) = search_result {
            widen_offer(&registry, &mut self.request.tools, &found, &self.kept_tools);
        }
        let reads = registry.read_only_names();
        drop(registry);
        // What the model is sent must fit its context, or the engine refuses the whole prompt.
        self.fit_request(&reads);
    }

    /// Swaps the system prompt for the one that goes with the tool search, once, when the search
    /// joined the offer (spec 087 research R6.3). The tools changed with it, so a local model reads
    /// its prompt anew from the start either way.
    fn use_search_prompt(&mut self) {
        let Some(prompt) = self.search_prompt.take() else {
            return;
        };
        match prompt.apply(self.request.system_prompt.as_deref()) {
            Some(next) => self.request.system_prompt = next,
            None => log::warn!("chat: the system prompt changed; it keeps the first step's"),
        }
    }

    /// The turn's last step at the round cap (spec.md FR-016): the model is told not to call a tool
    /// and to say what it found and what is left, so the answer does not end empty. The tool list
    /// stays in the request: the history holds `tool_use` and `tool_result` blocks, and Anthropic's
    /// API refuses a request with those and no tool definitions. A call the model makes anyway is
    /// not run. The instruction is only in the request, not a row of the conversation. The answer
    /// carries `ToolLimitReached`; an error or a cancellation ends the turn as it would anywhere
    /// else, and a step that gave no text ends it with an empty row that keeps the step's usage.
    pub(super) async fn wrap_up(&mut self) {
        if self.cancel.is_cancelled() {
            self.end_cancelled().await;
            return;
        }
        self.request.messages.push(LlmMessage {
            role: ChatRole::User,
            content: WRAP_UP_INSTRUCTION.to_owned(),
            attachments: Vec::new(),
        });
        let mut attempt = 0;
        let mut step = self.run_step(None, &mut attempt).await;
        // A step with no text (or only blanks) ends as an empty row; its usage is kept.
        if step.assembled.trim().is_empty() {
            step.assembled.clear();
        }
        self.finish_turn_as(step, FinishReason::ToolLimitReached)
            .await;
    }
}
