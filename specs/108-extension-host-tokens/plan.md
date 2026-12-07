# Implementation Plan: The host tells extensions the colours (design system, step 2)

**Branch**: `docs/108-host-tokens` | **Date**: 2026-12-03 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/108-extension-host-tokens/spec.md`; agreed design in
[`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md); the receiving
side is [spec 107](../107-design-system-tokens/spec.md) (step 1).

## Summary

The appearance code already derives the final colours once, for the scheme on screen, every time anything changes
(`useAppearance().tokens`, set by `apply()` which also runs on a change of the scheme, the system's included). This
spec puts that map into the context that frames receive:

1. **haex-vault, frontend**: a pure function turns the derived tokens into the map the layer expects (translates the old
   neutral names, drops the two that would change meaning, keeps only names of the host list; since spec 115 the
   translation is gone and the function only filters), and `useExtensionHost`
   sends it together with scheme and language in one call, throttled so a slider drag does not flood.
2. **haex-vault, Rust**: `HostContext` holds the map, `extension_host_context_set` takes it, `context_of` puts it into the
   answer of `extension_context_get` and into every `haextension:context:changed`; the stored value is bounded and
   compared, so an unchanged context emits nothing.
3. **`haex-space/vault-sdk`**: `ApplicationContext.tokens` as an optional flat string map. Data only. This part is its
   own pull request in that repository and, because its constitution demands the speckit workflow for a primary
   landing, gets a short spec of its own there (stage B below).

No extension and no layer code changes here. The tests in this repository run the host side; the end to end check
(SC-001) needs step 1 merged and an extension that extends the layer.

## Technical Context

**Language/Version**: TypeScript (Nuxt 4 / Vue 3, Node 22.19+ type stripping for the `scripts/check-*.ts` runs) and Rust
(Tauri 2) in haex-vault; TypeScript in the SDK.

**Primary Dependencies**: none new. Rust: `serde_json`, `std::collections::BTreeMap`. TypeScript: Vue's `watch`.

**Storage**: none. The map lives in memory in `ExtensionHost` next to scheme and language; nothing is persisted (the
appearance itself is stored as before, spec 035).

**Testing**: `node --test scripts/check-*.ts` for the pure frontend parts (`check:appearance` style; one new
`scripts/check-extensions-host-tokens.ts`, picked up by the `check:extensions` glob); `cargo test` for the Rust context in a
`*_tests.rs` file next to the module; vitest in the SDK. The `check:*` scripts run in a Node sandbox without DOM
globals, so the pure function lives in `src/lib/` and imports with relative `.ts` paths like `src/lib/appearance`.

**Target Platform**: desktop (Linux, macOS, Windows) and Android through the same code; no platform branch.

**Project Type**: desktop and mobile app (Tauri) plus a TypeScript SDK in another repository.

**Performance Goals**: the colours reach an open frame within 1 s of a change (SC-001); at most 10 changes per second
per frame while a control is dragged (SC-004).

**Constraints**: one derivation (FR-003); a context grows by under 4 KB (SC-006); no new way for an extension to set
the context (FR-011); no alias of an old name and no compatibility shim beyond FR-016's one translation point.

**Scale/Scope**: 23 names sent of the 27 (research R2), 20 frames at most in practice.

**Evidence snapshots (2026-12-03)**: SDK behavior was read at
`haex-space/vault-sdk@1624dc6d0c01d172fbd273865ca18734d4cbbd10` (6.1.0); the layer plugin was read at
`haex-space/haextension@ccabe90f34a9a3abc18823f7da8774088fcb46cd` (PR 196). These are the immutable source
revisions for the findings below, not the later merge revisions tracked by T021 and T026.

**Merged (2026-12-03)**: stage A is `haex-space/haex-vault@faaca5b659f147db73ef7b79a4c8248c56f2da9c` (PR 1250), stage B is
`haex-space/vault-sdk@069ace0020e305f30a0bd8945b9d0fb70232c4ae` (PR 124), released as `@haex-space/vault-sdk` **6.2.0**.
The extensions of step 4 move to 6.2.0 or later. Open: the hand check T018 and the end to end check T027 and T028.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

| Principle                                         | Check                                                                                                                                                                                                                          |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| I. No secrets in git                              | Pass. Colours only.                                                                                                                                                                                                            |
| II. No local absolute paths                       | Pass. Repository-relative paths in all committed files.                                                                                                                                                                        |
| III. Identity is device-independent               | Pass. The map carries no identity (FR-017).                                                                                                                                                                                    |
| IV. Cross-repo references pin immutable revisions | Pass. See the pinned evidence snapshots above; implementation merge revisions are tracked separately in the tasks.                                                                                                             |
| V. External sources opt-in                        | Not affected.                                                                                                                                                                                                                  |
| VI. Self-modifying instructions review-gated      | Not affected.                                                                                                                                                                                                                  |
| VII. Relay unavailability                         | Not affected.                                                                                                                                                                                                                  |
| VIII. No concealment instructions                 | Pass.                                                                                                                                                                                                                          |
| Workflow                                          | Topic branch per stage, pull request, rebase-merge or merge-commit (no squash), Conventional Commits; the Rust tests in `*_tests.rs` files, never inline; the SDK stage follows that repository's constitution (its own spec). |

Post-design re-check: unchanged; the contracts add a field to a context that frames already receive and no new
source, path or capability.

## Project Structure

### Documentation (this feature)

```text
specs/108-extension-host-tokens/
├── plan.md              # This file
├── research.md          # R1-R8
├── data-model.md        # the context, the token map, the host list
├── quickstart.md        # how to verify by hand
├── contracts/
│   └── context.md       # the context fields, the Tauri command, the event, the SDK type
├── checklists/requirements.md
└── tasks.md             # Phase 2 ($speckit-tasks, not created here)
```

### Source Code

```text
haex-vault (this repository)
├── src/lib/extensions/hostTokens.ts            # HOST_TOKEN_NAMES, hostTokensOf(): translate, filter (pure)
├── src/lib/extensions/throttleLatest.ts        # leading + trailing throttle that never drops the last value (pure)
├── src/composables/useExtensionHost.ts         # watches scheme, locale, tokens; one call per change
├── scripts/check-extensions-host-tokens.ts     # node --test (the check:extensions glob): names, translation, parity with derive, throttle
├── src-tauri/src/extensions/host.rs            # HostContext.tokens, set_context(theme, locale, tokens)
├── src-tauri/src/extensions/host_tests.rs      # new, registered in mod.rs like capabilities_tests: bounds, dedupe
├── src-tauri/src/extensions/bridge/methods.rs  # context_of adds "tokens"
├── src-tauri/src/extensions/bridge/dispatch_tests.rs   # context_get carries tokens
├── src-tauri/src/extensions/commands/frames.rs # extension_host_context_set takes tokens
└── specs/017-extension-host/contracts/tauri-commands.md  # the command's line updated

haex-space/vault-sdk (own pull request, own spec)
├── src/types.ts                                # ApplicationContext.tokens?: Record<string, string>
└── src/__tests__/types.test.ts                 # the field is optional, a flat string map
```

**Structure Decision**: the translation and the throttle are pure functions in `src/lib/extensions/` so the Node
sandbox checks can run them; `useExtensionHost` only wires them. The map is built where the appearance already
derives (no second derivation, FR-003). Rust stores and forwards; it does not know colour semantics, only the shape
(names and sizes), so the host list is not duplicated in Rust (research R5).

## Stages

Each stage is one pull request and stays green alone.

| Stage | Content                                                                                                                                                                                        | Stories    | Verifies by                                           |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- | ----------------------------------------------------- |
| A     | The host, both halves in one pull request: Rust (`HostContext.tokens`, command parameter, bounds, tests, the 017 contract line) and frontend (`hostTokens.ts`, `throttleLatest.ts`, the watch) | 1, 2, 3, 5 | `cargo test`; `pnpm check:extensions`; quickstart 1-3 |
| B     | SDK (other repo): own spec, `ApplicationContext.tokens`, test, release as a minor version                                                                                                      | 4          | vitest, typecheck; quickstart 4                       |
| C     | End to end by hand with an extension that extends the layer (needs step 1 merged and an SDK with the field in the extension)                                                                   | 1, 2, 3, 5 | quickstart 5; the result goes into the spec           |

Rust and frontend are one pull request because the command's new parameter is required (no default, no shim): a
Rust-only change would break the window's call until the frontend sends it. B is independent of A: an extension reads
`context.tokens` untyped until B releases (spec assumption, verified in research R6). C comes last.

## Risks

- **A neutral `secondary` sent as `secondary`** would paint the brand colour grey in every extension: the translation
  drops neutral `secondary` and its foreground, and a test fails if any name in the map is `secondary`, `tertiary` or
  an old name (research R2).
- **Flooding while a control is dragged**: throttled in the frontend (R3); Rust drops an unchanged context.
- **The two name lists drifting** (host copy, layer's list): pinned by a test now, compared with the layer's own list in
  step 3 when haex-vault consumes it (R5). Until then a change of the layer's list needs a change here; the layer's
  `DESIGN.md` and spec 107 contract name this spec.
- **A frame opened between a change and its event** gets old or new, never a mix, because scheme, language and map
  are one call and one stored value (R4).

## Complexity Tracking

No violations to justify.
