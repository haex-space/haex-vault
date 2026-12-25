# Feature Specification: Second local inference engine (llama.cpp)

**Feature Branch**: `070-llama-cpp-engine`

**Created**: 2026-10-29

**Status**: Implemented: llama.cpp is the only local engine since 2026-11-06 (`9a11436be`). Open: T003 (devShell `cmake`), T037 (iOS), T040 (Android emulator run), T041 (documentation), T044 and T045 (wrap-up)

**Input**: User description: "Are there alternatives to mistral.rs that would make sense here?" – after
Qwen3.5 4B failed to load as GGUF (operator, 2026-10-29)

## Background

_The state on 2026-10-29, before this spec was built._

- HaexVault loads local models only through mistralrs (`llm/local/loader.rs`, GGUF, CPU/CUDA/Metal).
- Qwen3.5 (`general.architecture = qwen35`) and Gemma 4 (`gemma4`) cannot be loaded this way. In its GGUF
  path mistralrs knows only Llama, Qwen2, Qwen3, Qwen3MoE, Phi, Mistral3 and a few older architectures.
- Upstream this is open and not in sight: issue #2125 (qwen35) open since May, its finished fix PR #2129
  without any review; issue #2098 (gemma4) without a reply; PR #2425 (error instead of panic) open.
  New models reach mistralrs through safetensors and dedicated loaders, not through GGUF. State:
  2026-10-29, v0.9.5 on GitHub.
- Until then HaexVault refuses unknown architectures with a clear message (PR #640) and does not list
  Qwen3.5 and Gemma 4 in the catalog.

## Idea

llama.cpp (Rust binding `llama-cpp-2`) is the local engine behind the existing adapter. It reads the same GGUF files
and usually supports new architectures within days.

_Amended 2026-11-06 (`9a11436be`, #855): the idea was a second engine beside mistralrs. US5 was decided for one engine,
and the mistralrs and Whisper runtimes were removed. Where the user stories below compare or fall back to mistralrs,
they describe the state while both engines existed._

Not part of this spec: an `llama-server` sidecar (one binary per platform, impractical on a phone),
Ollama or LM Studio (already usable today as an external API provider), a switch to safetensors with
in-situ quantisation.

## User Scenarios & Testing _(mandatory)_

### User Story 1 – Spike: Qwen3.5 loads and answers (Priority: P1)

A throwaway test (like `multimodal_spike_tests.rs`, ignored, manual only) loads the existing
`Qwen_Qwen3.5-4B-Q4_K_M.gguf` through `llama-cpp-2` and generates an answer.

**Why this priority**: It decides whether the path holds before anything is built.

**Independent Test**: The spike runs on the development machine (CUDA, 8 GB) and on CPU and reports load
time, tokens per second, peak VRAM and peak RAM, each compared with Qwen3 4B through mistralrs.

**Acceptance Scenarios**:

1. **Given** the Qwen3.5 GGUF, **When** the spike loads it, **Then** a coherent answer comes back.
2. **Given** the same hardware, **When** Qwen3 4B runs through both engines, **Then** tokens per second
   and memory are in the same order of magnitude.
3. **Given** a build with mistralrs and `llama-cpp-2` together, **When** CUDA is active, **Then** both
   build and run in the same process (candle Whisper, ONNX speech recognition and llama.cpp do not
   interfere).
4. **Given** the Android and iOS targets, **When** `llama-cpp-sys-2` is cross-built for
   `aarch64-linux-android` and `aarch64-apple-ios`, **Then** both builds succeed. If one fails, that
   platform is reported as a blocker before any further work (see US4).

---

### User Story 2 – Tool calls and thinking mode (Priority: P1)

The spike shows that a tool call in the model output arrives cleanly as a `ToolCall` and that thinking
mode (`reasoning_requested`) is emitted separately from the answer text.

**Why this priority**: Chat and agents (specs 032, 021) depend on tool calls. Without them the engine is
worthless for HaexVault. mistralrs delivers this ready-made today; llama.cpp provides chat template and
parser only in part through the Rust binding.

**Independent Test**: The example sentences of the tool evaluation (spec 032, `eval-results.md`; 83 at set
version 5, measured 2026-10-30) run through the new engine with Qwen3 4B; the result is not below the one measured through mistralrs.

**Acceptance Scenarios**:

1. **Given** a prompt with tools, **When** the model produces a call, **Then** it appears as a `ToolCall`
   with valid JSON, and no `<tool_call>` text ends up in the answer text.
2. **Given** `reasoning_requested = false`, **When** Qwen3.5 answers, **Then** no thinking text appears.
3. **Given** the chat-template probe (spec 032 R8), **When** it runs with the new engine, **Then** it
   reaches the same decision as through mistralrs.

---

### User Story 3 – Engine behind the adapter, catalog re-enables models (Priority: P2)

After a successful spike there is a `LlamaCppAdapter`, and the loader runs every local model through it. Qwen3.5 (and
Gemma 4, if it loads) return to the catalog.

**Independent Test**: Load Qwen3.5, hold a conversation with a tool call, cancel in the middle of a stream.

**Acceptance Scenarios**:

1. **Given** an installed Qwen3 4B, **When** it is loaded, **Then** it runs through llama.cpp.
2. **Given** an installed Qwen3.5, **When** it is loaded, **Then** it runs through llama.cpp.
3. **Given** an architecture no engine knows, **When** it is loaded, **Then** the clear error from PR
   #640 appears, never a hanging loading indicator.
4. **Given** a running stream, **When** the user cancels, **Then** generation ends within one second (as
   today through `AbortHandle`).

---

### User Story 4 – Android and iOS (Priority: P2)

The engine builds and runs on the phone (ADR 0010), at least for the two phone profiles. Android comes
first, iOS follows.

**Why this priority**: FR-006 requires every platform that offers local models today. llama.cpp supports
both (Android via the NDK on CPU, iOS with Metal), but the Rust binding `llama-cpp-2` is untested for us:
its `build.rs` has an Android branch and only a generic Apple branch (no iOS-specific one), and its issue
tracker holds no iOS reports either way. iOS is therefore the larger risk.

**Independent Test**: Android build in the devshell, emulator run with Qwen3 0.6B, then a check on a real
phone. For iOS, a cross-build and, on a Mac, a run on a device or simulator.

**Acceptance Scenarios**:

1. **Given** the Android build, **When** a model is loaded, **Then** the same memory limits and
   indicators apply as with mistralrs.
2. **Given** the iOS build, **When** a model is loaded, **Then** it runs through Metal or, if that fails,
   on CPU, with the same memory limits and indicators.
3. **Given** a platform where the engine does not build or run, **When** a model is loaded, **Then** a clear error
   appears; the gap is recorded as a bug (FR-006).

### User Story 5 – One engine or two (Priority: P3)

The measurements lead to a decision on whether llama.cpp eventually replaces mistralrs entirely.

**Decided** (operator, 2026-10-31; done 2026-11-06, `9a11436be`): llama.cpp is the one local engine.

## Edge Cases

- A GGUF with a quantisation type the engine does not know (IQ4_XS, for example): clear
  error message, no crash.
- Two engines in memory at the same time (chat and model job): shared memory budget from spec 055.
- A crash in the C++ code takes the process down; unlike a Rust panic it cannot be caught.

## Requirements _(mandatory)_

- **FR-001**: The spike MUST show that Qwen3.5 loads, answers and delivers tool calls before any
  production work (US1, US2).
- **FR-002**: The engine MUST run behind the common adapter types (`AdapterStream`, `ToolCall`, `StreamChunk`); chat
  code and frontend do not change.
- **FR-003**: Every local model MUST run through llama.cpp, whatever its `general.architecture`; which files load is
  not decided by a list in the catalog. _(Amended 2026-11-06, `9a11436be`: the engine was chosen by architecture
  between mistralrs and llama.cpp.)_
- **FR-004**: An architecture that no engine loads MUST fail immediately with a clear message.
- **FR-005**: The build MUST stay possible without llama.cpp (its own feature, like `llm-cuda`), so
  `--no-default-features` builds and CI do not get slower.
- **FR-006**: The engine MUST run on every platform where HaexVault offers local models (Linux, Windows, macOS,
  Android, iOS). A gap is a bug, not a decision. _(Amended 2026-11-06, `9a11436be`: there is no other engine to fall
  back to; iOS has no proven build until T037.)_
- **FR-007**: The catalog MUST list a model only once it demonstrably loads and answers through the
  engine (checked in a test, not by hand).

### Key Entities

- **Engine**: llama.cpp, never chosen by the user.
- **LlamaCppAdapter**: the adapter of local models.

## Success Criteria _(mandatory)_

- **SC-001**: Qwen3.5 4B loads and answers on the development machine through llama.cpp.
- **SC-002**: The example sentences of the tool evaluation (spec 032) reach, with Qwen3 4B through the new engine, at
  least the value measured through mistralrs before its removal.
- **SC-003**: Tokens per second for Qwen3 4B are no more than 20 % below mistralrs. (Provisional
  threshold; the spike fixes it.)
- **SC-004**: The loading indicator never hangs on any file; each one fails after at most 60 seconds
  with a message.
- **SC-005**: The build time of the default build without the new feature does not change.
- **SC-006**: The Android emulator run with Qwen3 0.6B and the iOS cross-build both succeed, or the
  spike names the exact blocker per platform.

## Assumptions

- `llama-cpp-2` (0.1.160, last updated 2026-10-15) loads `qwen35` (verified by the spike, see
  `research.md`). `gemma4` is in its llama.cpp but not yet loaded with a real file.
- The Nix devshell has libclang (`haex-crdt` needs it anyway) but **no cmake**; the spike had to bring
  its own. The devshell needs cmake before this engine can build in CI or for other developers.
- The phone profiles (Qwen3 1.7B and 0.6B) are the only models a phone can hold. Qwen3.5 4B (3 GB) and
  Gemma 4 (5.3 GB) are desktop models, so on phones the new engine at first loads the same models as
  today; its gain is on the desktop.
- The catalog files stay GGUFs from bartowski and lmstudio-community; download and integrity check do
  not change.

## Open Questions

- [NEEDS CLARIFICATION: Chat template and tool-call parsing – the spike showed the binding offers no
  Jinja and no tool-call parser (only the legacy `llama_chat_apply_template`, which fell back to plain
  ChatML for Qwen3.5), and Qwen3.5's own template asks for XML-style calls. So: Jinja via `minijinja`
  plus one parser per model family; is that acceptable, or do we patch the binding to expose
  llama.cpp's `common_chat` functions?]
- [NEEDS CLARIFICATION: After the spike, which goes into the catalog first: Qwen3.5, Gemma 4 or both?
  Gemma 4 also has open bugs through mistralrs and at 5.3 GB is much larger.]
- [NEEDS CLARIFICATION: How does llama.cpp CUDA behave together with candle CUDA in the same process
  (Whisper, Qwen3-VL through mistralrs)?]
- [NEEDS CLARIFICATION: Does `llama-cpp-sys-2` need an iOS-specific branch in its `build.rs` (it only
  distinguishes watchOS and other Apple targets), and do we patch it upstream or in a fork?]
- [NEEDS CLARIFICATION: A mistralrs fork with PR #2129 instead of a second engine? Less code, but we
  would maintain a foreign fork without maintainer review.]
