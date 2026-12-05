# Feature Specification: Protocol-hygiene probes for local models

**Feature Branch**: `docs/113-protocol-hygiene-probes`

**Created**: 2026-12-05

**Status**: Draft

**Input**: User description (operator, 2026-12-05): when a local model loads for the first time after its file is
new or changed, HaexVault checks once, before the model is offered in the chat, whether the model's output reaches the
chat in the right form: a tool call arrives as a call and not as
text, thinking stays out of the answer, and the answer after a tool result is not lost. The checks are a few fixed
requests at fixed settings; each gives a result with a named failure kind. The idea comes from the model-profile probes
of the ODS project (Osmantic/ODS). Not part of this spec: replacing the tool-use self-test of spec 032, Docker or ODS
itself, 1-bit models, cloud models.

## Background

- **What exists today.** After a local model loads for the first time, two checks decide whether it can call tools (spec
  032 FR-018a/b): a static look at the chat template (does it show tools at all?), and a self-test of five example
  sentences that counts how often the model chooses the right action. Qwen3-4B reaches 4 of 5 and takes about 1.3 minutes
  on a CPU (spec 032 `eval-results.md`). Both checks answer one question: _can this model choose a tool?_
- **What nobody checks.** HaexVault reads the output of a local model with a parser for each output format (spec 070;
  the Hermes, Qwen XML and Gemma 4 formats). A template the engine does not recognize can still load for requests without
  tools, so those models can reach the checks; a tool check is skipped when the template probe says it ignores tools. A
  fine-tune or a newer version of a known family, whose template matches a known format but whose output deviates from it,
  can fail in a way the self-test does
  not see: the call stays in the answer as text (`<tool_call>…`), the thinking is shown to the person as
  if it were the answer, or the answer after a tool result never comes. The self-test scores which action was chosen and
  with which inputs; it does not read the answer text for leftover markup. The person sees a broken chat and cannot tell
  whether the model is weak or the parser does not know it.
- **What the ODS project does.** It runs a short battery of fixed requests against a freshly loaded model (answer, tool
  call, tool round trip, thinking, vision, speed) at temperature 0 and a fixed seed, with one total time budget, and
  records for each probe a status and a failure class. This spec takes the part that fits HaexVault: the tool and thinking
  probes. The rest of the ODS stack does not apply.

## Clarifications

### Session 2026-12-05 (operator)

- Origin: a comparison of the ODS repository with the local model support of HaexVault. The only thing worth taking over
  is the behaviour probes; HaexVault already has hardware fit, verified downloads, context planning and a tool-use
  self-test.
- The checks extend the capability record and the self-test of spec 032; they are no second, parallel mechanism.
- Q: Does a failed check change what the chat does with the model? → A: No. It is a finding only (FR-011); consequences
  are for a later spec (operator, 2026-12-05).
- Q: For which local models do the checks run? → A: For every local model, including catalog models whose tool-use value
  is already known; the self-test's exemption (spec 032 FR-018b) does not apply, because the checks measure the output
  format, not the choice of a tool.
- Q: When do the checks run, how long does a result hold, and what happens after a run that did not finish? → A: At the
  first load of a model file that is new or changed (install, import, update), not at the end of a download, because the
  checks need the loaded model. A finished result holds until the file, the version of the checks or the version of the
  engine's output support changes. A check that did not finish has no result: the checks that finished keep theirs, and
  only the missing ones run again at the next load, until every check has a result (operator, 2026-12-05; refined in the
  plan so that a slow device converges).
- Q: Is the model available in the chat while the checks run? → A: No. The model is offered in the chat only after the
  checks have run; while they run, the chat shows that the model is being checked, so the person knows why it cannot be
  used yet (operator, 2026-12-05). This differs from the self-test of spec 032, which never blocks.
- Q: Can the person end the wait? → A: Yes, with "Skip" in the note of the chat. The run ends early, the checks that
  finished keep their results, the model is offered at once, and the missing checks run again at the next load (operator,
  2026-12-05).
- Q: Can the person pick another model or unload this one while the checks run? → A: No. The load holds the engine
  exclusively, as every load of a local model does today, so a pick or an unload is refused until the run ends; "Skip" is
  the way out (operator, 2026-12-05, analysis A2 option 1).
- Q: How does a failed check become visible beyond the settings page? → A: A passive hint at the model in the model
  picker for as long as a check has failed; no dialog, no block, no notification (operator, 2026-12-05).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A leaking tool call is found before the person meets it (Priority: P1)

A person installs a local model, for example a fine-tune or a newer version of a family HaexVault knows. When the model loads for the first time, HaexVault
asks it, before the model is offered in the chat, to call a harmless example tool and reads what comes back. If the call arrives as a call, the check passes. If
the call arrives as text in the answer (`<tool_call>`, `[TOOL_CALLS]`, `<function=` or the like), or the arguments are not
valid, the check fails and says which kind of failure it was (a model that makes no call at all is a third kind).

**Why this priority**: This is the failure the self-test cannot see and the one that turns a chat with tools into a chat
full of raw markup. It is the reason for the feature.

**Independent Test**: Feed the check the raw output of a model that writes its call as plain text, and the raw output of a
model that writes it correctly. No model has to load; the first is `leaked tool call`, the second passes.

**Acceptance Scenarios**:

1. **Given** a model whose output holds a well-formed call, **When** the check runs, **Then** the result is "passed" and
   no text of the call is in the answer.
2. **Given** a model whose output holds a call as visible text in the answer, **When** the check runs, **Then** the result is
   "failed" with the kind "tool call leaked into the answer".
3. **Given** a model that answers in plain words and makes no call, **When** the check runs, **Then** the result is "failed"
   with the kind "no call made", which is a different kind from a leak.
4. **Given** a call with arguments that are not valid for the tool, **When** the check runs, **Then** the kind is "call
   not valid".

---

### User Story 2 - Thinking stays out of the answer (Priority: P1)

For a model whose template can switch thinking on and off, HaexVault asks a short question twice, once with thinking off and once with it on. With thinking
off the answer holds no recognized thinking markers; with thinking on the thinking goes to the thinking part and the answer
holds none of the markers (`<think>`, channel markers and the like). Plain prose cannot be distinguished reliably from an
ordinary answer, so unmarked reasoning prose is out of scope.

**Why this priority**: Thinking text shown as the answer is the other visible parser failure; it appears with the same new
families as US1.

**Independent Test**: Feed the check raw output with a recognized thinking marker in the answer and raw output without one,
once with thinking requested and once without.

**Acceptance Scenarios**:

1. **Given** thinking off, **When** the model answers, **Then** no recognized thinking marker is in the answer.
2. **Given** thinking on, **When** the model answers, **Then** the thinking is in the thinking part and the answer is free of
   markers.
3. **Given** a model whose thinking cannot be switched, **When** the check would run, **Then** it is skipped, not failed;
   thinking markup is still looked for in the answer of every other check.

---

### User Story 3 - A tool result gets an answer (Priority: P2)

HaexVault gives the model the example tool call with a result and asks for the final answer. The check passes when an
answer comes that is not empty, not another call, and free of markup.

**Why this priority**: A model can make a clean first call and still lose the second step when its template renders tool
results badly. This is a step further than US1 and can ship after it.

**Independent Test**: As in US1, with the raw output of the second step of a conversation.

**Acceptance Scenarios**:

1. **Given** a call and its result, **When** the model answers, **Then** the check passes when the answer is text, not
   empty and free of markup.
2. **Given** an answer that is empty or only another call, **When** the check runs, **Then** it fails with "no answer after
   the result".

---

### User Story 4 - The person and the maintainer see what was found (Priority: P2)

On the settings page of the model, the person sees for each check its result in plain words: passed, failed with the kind and
a one-sentence explanation, skipped, or not finished. A failed check says what it means for the chat in words the person can
act on (for example: "this model showed its tool call as text; the parser may need an update"). A maintainer finds the
same result with the kind in the diagnostic log, enough to open a parser issue for the model family without asking the
person for more. The person can run the checks again.

**Why this priority**: The result has no use if nobody sees it; but the checks themselves (US1–3) deliver value to the
maintainer even before the page exists, through the log.

**Independent Test**: Load a model with a known leak; open its settings page; it shows the failed check and kind; the log
has the same entry.

**Acceptance Scenarios**:

1. **Given** a finished run, **When** the person opens the model's settings, **Then** each check shows its result and, if
   failed, its kind and meaning.
2. **Given** a run that did not finish (the person skipped, closed the vault, or the time budget ran out), **When**
   the page is opened, **Then** it says "not finished" and offers to run again; no half result is shown as a verdict.
3. **Given** a finished run, **When** the person chooses to run again, **Then** the model is loaded through its normal
   activation path if needed, the checks run again, and their new results replace the earlier results.
4. **Given** a model with a failed check, **When** the person looks at the model in the model picker, **Then** a short
   hint marks it, leading to the settings page; the model stays selectable and nothing else changes. When the checks have
   passed on a later run, the hint is gone.

---

### User Story 5 - Speed is recorded (Priority: P3)

During the checks HaexVault records how many tokens per second the model produced, and shows it next to the results, so a
person can see whether a model is usable on this device.

**Why this priority**: Useful, but no failure of the output; it costs nothing extra because the checks generate text anyway.

**Independent Test**: Run the checks with a model that generates a known number of tokens in a known time; the page shows the
rate.

**Acceptance Scenarios**:

1. **Given** a finished run, **When** the person opens the model's settings, **Then** the speed of the run is shown as a
   number of tokens per second, with the note that it is one measurement on this device.

---

### Edge Cases

- A model that cannot call tools according to the template check (spec 032 FR-018a): the tool checks are skipped; the
  thinking checks still run.
- The person wants to write to the model while the checks run: the chat says the model is being checked and holds the
  message field; the person can skip the checks and write at once. Picking another model or unloading this one is refused
  while the checks run, as any second load is today, until the run ends or the person skips.
- The vault closes during a run: the run ends at once; the checks that finished keep their results, the others run again at
  the next load of that model.
- A run that did not finish (skipped, closed vault, budget used up): the model is offered in the chat
  anyway once the run has ended; a budget that ran out never keeps a model from the person. The checks that did finish
  before the end keep their results; only the others run again at the next load, so a slow device gets through them over
  a few loads instead of waiting the whole budget at every load.
- A check whose request ends in an engine error is finished with the status "error", not "failed": an error is no
  evidence about the model's output format. The result is kept and shown, it does not run again at the next load, and the
  person can run the checks again from the settings page (FR-014).
- A request whose 90-second per-check deadline expires is stored as `error`, not `failed`; a check that cannot start or
  finish before the shared budget is exhausted remains "not finished". The model is not blamed for a slow device, and a
  pathological request does not block every later load forever.
- The same model file is loaded again: the earlier result stands; the checks do not run at every load.
- The model file is replaced by another file with the same name, or the parser support of HaexVault changes in a new
  version: the earlier result no longer applies and the checks run again at the next load.
- A device with little memory or no graphics card: the checks must still end inside the time budget; they are never a reason
  to load the model differently from how the chat would.
- The example tool and texts are fixed product text: they hold nothing of the person's data, and the result holds no text
  of the person's conversations.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: When a local model loads for the first time after its file is new or changed (installed, imported or
  updated), HaexVault MUST run the checks before the model is offered in the chat, also for a model whose tool-use value
  the provider or the catalog already states (the self-test of spec 032 is skipped for those; these checks are not). The
  checks MUST NOT load a model that the chat did not ask for, in particular not at the end of a download. The end of the
  vault ends the checks. While they run, the load holds the engine as every load of a local model does, so another model
  cannot be picked and this one cannot be unloaded until the run ends; "Skip" (FR-019) is the way out.
- **FR-002**: The checks MUST use fixed texts, one fixed example tool, fixed settings with no randomness as far as the model
  allows, and a bounded length of answer, so that a run is repeatable and two runs of the same model give the same results.
- **FR-003**: The checks MUST share one time budget for the whole run. A check that cannot start or finish inside the budget
  MUST end as "not finished", never as "failed". Each started request MUST also have a 90-second deadline; reaching that
  per-check deadline before the shared deadline writes a completed `error` result so a pathological request does not block
  every later load forever; if the shared deadline arrives first, the check is not finished. The shared budget MUST be longer
  than the per-check deadline so a request that does not return reaches its own deadline first.
- **FR-004**: The tool check MUST tell apart at least these kinds of failure: the call arrived as text in the answer; no call
  was made; the call was made but its arguments are not valid. An engine error has status `error`, not a failure kind.
- **FR-005**: The thinking checks MUST run with thinking off and with thinking on for a model whose template can switch
  thinking on and off, and MUST fail when a recognized thinking marker is found in the answer in either case. Plain prose
  cannot be reliably classified as reasoning rather than an answer and is out of scope. For another model the checks are
  skipped; thinking markup is still looked for in the answer of every other check.
- **FR-006**: The round-trip check MUST give the model a call with its result and MUST fail when the answer is empty, is only
  another call, or holds markup.
- **FR-007**: What counts as leftover markup MUST be one list that covers every output format the engine reads (spec 070), and
  a new format MUST add its markers to that list in the same change that adds its parser.
- **FR-008**: The verdict of each check MUST be decidable from the raw text a model wrote, read by the engine's own output
  parser, so that it can be tested with recorded outputs, without loading a model.
- **FR-009**: Each result MUST name its check, its status (passed, failed, skipped, error), for a failure its kind, and the
  version of the checks that produced it. A check that did not finish has no result; it is shown as "not finished".
- **FR-010**: The checks MUST NOT replace or change the tool-use self-test, the template check, or the rule of spec 032
  FR-015 that ranks where a tool-use value comes from.
- **FR-011**: A failed or not finished check MUST be a finding only: it is shown to the person and the maintainer (FR-012)
  and MUST NOT change what the chat offers the model, in particular not the tool-use value of spec 032. A later spec may
  attach consequences to a finding. Reason: a wrong automatic "not supported" on a model that only needs a parser fix would
  hide a model the maintainer could repair (operator, 2026-12-05).
- **FR-012**: The result MUST be kept per model on this device, shown on the model's settings page, and written to the
  diagnostic log with its kind. It MUST NOT hold any text of a conversation of the person.
- **FR-013**: A finished result applies to the SHA-256 of the file actually loaded under a version of the checks and of the
  engine's output support, including override loads. HaexVault MUST hash that file even when the trusted registry hash is
  `NULL`, and MUST NOT update the registry hash as a side effect of checking.
  HaexVault MUST run the checks again when the file or either version has changed, and MUST NOT run them again otherwise
  (apart from FR-014). A check that did not finish is no result and a run that ended early keeps the results of the checks
  that finished: HaexVault MUST run only the missing checks again at the next load, until every check has a result.
- **FR-014**: The person MUST be able to run the checks again from the model's settings page.
- **FR-015**: All checks MUST be finished within two minutes of their start on a device without a graphics card with the
  standard model (Qwen3-4B), counted without the tool-use self-test, which keeps its own limit (spec 032 SC-002a). This is
  met by measurement; the budget of FR-003 is the safety net for slower devices, not the way to meet it.
- **FR-016**: The checks apply to local models only. Models reached through a provider with an API key are out of scope.
- **FR-017**: While a model has a failed check, the model picker MUST show a passive hint at that model that leads to the
  model's settings page. The hint MUST NOT be a dialog, MUST NOT block or hide the model, and MUST NOT appear for a check
  that is skipped, not finished, or ended in an error.
- **FR-018**: While the checks run, the chat MUST say that the model is being checked for first use, in the status line of
  the model's load, and MUST keep the message field held, so the person knows why the model cannot be used yet. When the run ends, whatever its
  result, the model MUST be offered at once. Which models take part is FR-001; a model whose finished result still holds is
  offered without a wait.
- **FR-019**: The note of FR-018 MUST offer "Skip". Skipping ends the run at once, including the request in flight, keeps
  the results of the checks that had finished, offers the model in the chat, and the missing checks run again at the next
  load (FR-013).

### Key Entities

- **Check**: One fixed request against a loaded model with a fixed way to read the answer (tool call, tool round trip,
  thinking off, thinking on). Has a name and belongs to a version of the check suite. The speed is not a check: it is
  derived from the finished ones.
- **Check result**: The outcome of one check for one model file: status, failure kind if failed, the time it took, and the
  version of the suite and of the engine's output support it ran under. Holds no conversation text.
- **Failure kind**: A named reason a check failed, from a fixed list (call leaked into the answer, no call made, call not
  valid, thinking leaked into the answer, no answer after the result). A maintainer reads it to know where to look.
- **Check suite version**: The identity of the fixed texts, the example tool and the rules that read the answer. A change
  to any of them makes earlier results stale. The output formats the engine reads and their markers have a version of
  their own, with the same effect.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: For a set of recorded outputs that includes one example of each failure kind and one clean output for each
  output format HaexVault reads, every failure is found with its kind and no clean output is reported as failed.
- **SC-002**: A person who loads a model with a known leak sees a failed check with its kind on the model's settings page
  within two minutes of the start of the checks on a device without a graphics card, and the chat said during the whole
  time why the model could not be used yet.
- **SC-003**: While the checks run, the person can skip them and write to the model being checked within one second of
  pressing "Skip"; the chat said why the model could not be used until then.
- **SC-004**: Two runs of the same model file on the same device give the same status and kind for every check that
  finishes with a model response. Operational errors and deadline outcomes are excluded because they describe the run, not
  the model's output.
- **SC-005**: A maintainer can name the output format and the failure kind of a failing model from the diagnostic log alone,
  without asking the person for more.
- **SC-006**: No result and no log line of the checks contains text of a conversation of the person.

## Assumptions

- The result is device-scoped: it depends on the model file and the engine's output support and speed on this device, and
  the same model name can be another file on another device. Rows are keyed by this device's UUID, so a copied or synced
  row from another device does not count as this device's result. Spec 112 classifies the table as clearable because the
  checks can be run again.
- Vision is not part of the first version: the catalog has few vision models and no leak of the kind described here is known
  for them. It can be a later check.
- The example tool of the checks is a harmless fixed tool that exists for the check only; it is never offered to the person's
  chat and never runs.
- Whether a result can be sent to the maintainers as a parser report for a new model family is not decided here; the log
  entry of FR-012 is enough for a person to attach it to an issue by hand.
- The checks reuse what the tool-use self-test already has to run a request against the loaded model, and add no second way to
  talk to the engine; how they share it is for the plan.
- Time of the checks: they delay the first use of a new or changed model (up to the budget of FR-015), once per file. The
  self-test of spec 032 (about 1.3 minutes of CPU time for Qwen3-4B) stays a background task as today and starts after the
  checks; it never delays a message.
