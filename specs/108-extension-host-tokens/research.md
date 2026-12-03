# Research: The host tells extensions the colours (the host side)

Findings of 2026-12-03. "Verified" means read in the code in this session; everything else is a decision.

## R1: Where is the one derivation, and when does it run?

**Verified**: `useAppearance` (`src/composables/useAppearance.ts`) holds `tokens`, a `shallowRef` of the values
`derive(appearance, resolvedScheme())` returned, and exposes it read-only. `apply()` sets them on `<html>` and assigns
`tokens.value`; it runs when the vault's appearance loads, when a control is set or reset, when a synced change is
read, and, through `onColorSchemeApplied`, whenever the colour scheme is applied, the system's change included.
`clear()` sets `tokens` to `null`.

**Decision**: The host reads `useAppearance().tokens` and builds the map from it. No second call of `derive`, so a
value in an extension is by construction the value on haex-vault's page (FR-003, SC-002). `null` (no vault's
appearance applies) means an empty map.

**Rationale**: The values are already computed on every change that matters, in the scheme on screen; watching them
covers the scheme change, the system's change and a reset without extra listeners.

**Alternatives considered**: calling `derive` again in `useExtensionHost` (a second derivation, the thing FR-003
forbids); reading the values back from `<html>` (a DOM read, and the Node checks have no DOM).

## R2: Which names are sent, and how do the old ones map?

**Verified**: the appearance has 25 tokens (`TOKEN_CONTROL` in `src/lib/appearance/tokens.ts`); the layer's host list
(spec 107 contract `theme.md`) has 27 names. `secondary` and `secondary-foreground` of the appearance are the
neutral surface; in the layer `secondary` is a brand role.

**Decision** (the one translation point of FR-016, a table in `src/lib/extensions/hostTokens.ts`):

| Appearance token               | Sent as                    |
| ------------------------------ | -------------------------- |
| 19 tokens with the same name   | the same name              |
| `accent`                       | `hover`                    |
| `accent-foreground`            | `hover-foreground`         |
| `sidebar-accent`               | `sidebar-hover`            |
| `sidebar-accent-foreground`    | `sidebar-hover-foreground` |
| neutral `secondary`            | **not sent** (see below)   |
| neutral `secondary-foreground` | **not sent**               |

That is 23 names. The four of the 27 not sent are `secondary`, `secondary-foreground`, `tertiary` and
`tertiary-foreground`: the host has no value for the two brand roles until step 3 adds their controls, and the layer
keeps its defaults (Fuchsia, gold) for them.

**Rationale**: sending the neutral grey under the name `secondary` would turn every brand-secondary element of every
extension grey, the silent meaning change spec 107's design warns about. Dropping it is the only safe reading. `muted`
already carries the neutral value (it equals the old `secondary` in the defaults), so the neutral surface is not lost.
The four translated names are removed in step 3 when haex-vault renames them at the source.

**Alternatives considered**: send the old names as they are (the layer would not know them; `hover` would never
arrive); send neutral `secondary` under `muted` as well (a second, possibly different value for `muted`).

## R3: How are bursts coalesced?

**Decision**: A pure `throttleLatest(fn, 100 ms)` in the frontend: the first call of a burst runs at once, later calls
within the interval replace a pending one, and the pending one runs when the interval ends, so the last value is
always sent and a frame gets at most 10 changes a second (SC-004, FR-009). In Rust `set_context` compares the new
context with the stored one and reports unchanged without emitting (as it does today for scheme and language).

**Rationale**: a slider drag can produce a derivation per input event; the frontend is where that burst starts, and a
pure helper is testable with fake time in the Node checks. 100 ms is below what looks like lag and well within
SC-001's second.

**Alternatives considered**: `requestAnimationFrame` (not in the Node sandbox, no smoother than 100 ms for a remote
frame); throttling in Rust (a timer and state in the host for what the caller can do for free).

## R4: Atomicity of scheme, language and map

**Decision**: One Tauri call carries all three; Rust stores them under the one mutex `HostContext` already uses and
builds the answer and the event from the stored value. A frame asking in the middle gets the old or the new context,
never theme from one and map from the other (spec edge case).

## R5: Where does the host's list of names live, and what does Rust check?

**Decision**: The list lives once in haex-vault's frontend (`HOST_TOKEN_NAMES` in `hostTokens.ts`), pinned by a test against
the 27 names of the spec 107 contract. In step 3, when haex-vault consumes the layer, a test compares it with the layer's
`HOST_TOKEN_NAMES`. Rust knows the **shape**, not the list: at most 64 entries, a key matching
`^--[a-z0-9][a-z0-9-]{0,47}$`, a value of 1 to 120 characters from `[A-Za-z0-9 .,%/()#+-]`; an entry that fails is
dropped. That bounds the size (SC-006) and keeps a stray value from reaching a frame, without a second list to
maintain.

**Rationale**: the caller is haex-vault's own window (FR-011), so Rust guards the bridge to untrusted frames, not
against the window. A list in Rust would be a third copy.

**Alternatives considered**: the list in Rust (a copy to keep in step, no gain); no check in Rust (an unbounded string
map into every frame).

## R6: Does the SDK hand `tokens` on without a change?

**Verified** (`haex-space/vault-sdk@1624dc6d0c01d172fbd273865ca18734d4cbbd10`, 6.1.0): the iframe path asks
`extension_context_get` and stores the answer as `_context`; `processEvent` takes `event.data.context` of a
`haextension:context:changed` event and replaces
`_context` and notifies subscribers (`src/client/events.ts`, `src/client.ts`). Neither picks fields, so `tokens`
arrives at runtime with an SDK from before the change; only the type is missing (`src/types.ts`
`ApplicationContext`). The layer's plugin reads `$haexVault.state.value.context.tokens` duck-typed (spec 107 R6), so
it works before the SDK type exists.

**Decision**: stage B adds the type and a test; it is not a precondition of stage A.

## R7: Runtime modes

**Verified**: `Manifest::from_verified` ignores `displayMode` (spec 017 FR-014): haex-vault opens an extension only as
a tab. The SDK's `ExtensionRuntimeMode` still names `webview`, which haex-vault does not produce.

**Decision**: one delivery path (the frame's bridge, `extension_context_get` and the change event); the native-window
path of the SDK is not part of this spec and is not tested here.

## R8: When there is no appearance, and when there is no frame

**Decision**: Before a vault's appearance applies, and after `clear()`, `tokens` is `null`, so the map is empty; an
empty map reaches a frame as `tokens: {}`, which the plugin answers by removing what it set (spec 107 contract
`token-map.md`), so the layer's defaults show (they equal haex-vault's defaults). With no open vault `set_context` stores
the value first and finds no frame to tell (existing order in `extension_host_context_set`), which is FR-008.
