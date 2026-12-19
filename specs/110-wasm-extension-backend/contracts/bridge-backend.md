# Contract: calling a backend, and what a backend may call

Extends `specs/017-extension-host/contracts/bridge.md`. Spec 110, research R6 to R9.

## 1. From the frame: `extension_backend_call`

A method of the bridge allowlist, like any other. The frame session says who calls; the payload never does.

**Parameters**

```json
{ "operation": "parse", "payload": { "text": "..." } }
```

- `operation`: a string, 1 to 128 characters. The component dispatches on it; the host does not interpret it. It is not called `command`, because the SDK uses that word for the bridge method itself, and not `name`, because in native-window mode the SDK adds the extension's own `name` to the params of every command, which would replace it. The host passes it on to the component as the `name` field of the invocation JSON
  (`backend-world.wit`), which is unchanged.
- `payload`: any JSON value. At most 4 MiB serialized.

**Result**: the component's result as JSON, at most 4 MiB.

**Errors** (all `{code, message, details?}`, the `class` in `details.class`; see research R9):

| `details.class`         | Code | When                                                                                          |
| ----------------------- | ---- | --------------------------------------------------------------------------------------------- |
| `no_backend`            | 8001 | the extension has none, or the frame is a development frame                                   |
| `invalid_payload`       | 3001 | the parameters do not have this shape, or the payload is too large                            |
| `busy`                  | 7000 | the queue is full, or the call was not served in time                                         |
| `timeout`               | 7000 | the wall clock ran out (queue time included)                                                  |
| `out_of_cpu`            | 7000 | the fuel ran out                                                                              |
| `out_of_memory`         | 7000 | the memory limit refused growth                                                               |
| `result_too_large`      | 7000 | the result is over 4 MiB                                                                      |
| `invalid_result`        | 3001 | the component's result is not valid JSON                                                      |
| `backend_failure`       | 3100 | the component returned `err`, or trapped for any other reason                                 |
| `cancelled`             | 3101 | the extension was updated, disabled or removed while the call ran or waited                   |
| `permission_denied`     | 1002 | the first refused host call of the invocation was a denial, and the invocation ended in error |
| (as the host call gave) | 1004 | a host call raised the prompt and the invocation ended in error: the SDK waits and repeats    |

A disabled extension answers `8002` as for any bridge call (`is_enabled`), before a backend is touched.

**Permission prompt rule (R7).** If any `host.call` of the invocation returned `1004` or `1002` and the invocation ends
in an error of any kind, the frame receives the **first** such error instead of the component's. If the invocation ends
with a result, the frame receives the result. The SDK repeats the call after a `1004`, at most 8 times.

**Author rule.** A repeat runs the whole backend again from a clean state. Make every request that may prompt before
the first write, or make writes idempotent.

## 2. From the component: `host.call`

`host.call(method, params_json) -> result<json, error_json>` (see `backend-world.wit`).

1. The method name is looked up in `NOT_FOR_BACKENDS` (below). In the list, or not a method at all: `8000` not
   supported, as for an unknown method. The list is `extension_backend_call` (FR-024) and the four WebSocket calls (spec 123 FR-020).
2. Otherwise `dispatch::call` runs it with the `CallContext` of the frame that started the invocation, so the enabled
   check, every permission check, the two-layer SQL check and the permission prompt are the ones the frame gets
   (FR-009, FR-011, FR-012). Identity is that session's `extension_id` and nothing the component sends (FR-013).
3. A method that is not local and quick runs on a worker and the invocation waits for it in 10 ms steps (research R12).
   The wait ends when the invocation's clock passes its deadline, the cancel flag is set (update, disable, removal, the
   vault's close) or the frame session is closed. A short local method is awaited to its end instead, so a change of the
   extension never overtakes a write in flight (research R12). The guest then gets an error of the class `timeout` or `cancelled`, and
   the invocation ends by the rule below. The worker is not killed; it ends by its own bound and its result is dropped.
4. A call that waits for the user (a dialog of haex-vault, a picker) stops the invocation's clock and fuel for the wait
   (research R13). The wait has its own bound of 300 s. The frame's end, a cancel and the vault's close end it at once and
   withdraw a dialog of haex-vault; a picker of the operating system stays open until the user closes it, and its answer
   is dropped.
5. After the call returns, the host checks the deadline and the cancel flag (research R2) and traps if either says stop.
6. A refusal or a failed host call is written to the extension's log with its class (FR-021).

### `NOT_FOR_BACKENDS` (parity, amended 2026-12-12)

A backend may call every method the frame may call (FR-009), with the same checks, the same prompts and the same
effect. The exceptions:

| Method                                                                                                             | Why                                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `extension_backend_call`                                                                                           | a backend must not start an invocation, its own included (FR-024, recursion)                                                                            |
| `extension_web_socket_open`, `extension_web_socket_send`, `extension_web_socket_ack`, `extension_web_socket_close` | a connection belongs to the frame that opened it and ends with it; a backend has no frame of its own to own one (spec 123 FR-020, checklist question 4) |

Methods that show something or act on the frame (dialogs, pickers, header, tab attention, events) act on the frame that
started the invocation. If that frame is closed they fail with a typed error and show nothing (FR-010).

Adding a name to the list is a change to this table, to `bridge/backend_methods.rs` and to its test, and is reviewed like
any bridge change. A new bridge method needs no entry: it is available to backends from the day it is in the allowlist.

**Checklist for the author of a new bridge method** (put in the method's doc comment): what happens if the method is
called twice in a row from a clean state (the repeat of the author rule); whether it can block, and on what (then it is
not inline, `host_runner.rs`, and its wait has a bound of its own); whether it waits for the user (then it waits through
`blocking::user_wait`); and whether it starts something that outlives the call (then the extension owns it and the
existing end conditions apply).

**Inline methods** (run on the invocation's thread, no worker): the database methods, the key-value methods, the log
methods and the context methods. The list is `INLINE` in `host_runner.rs`, pinned by a test. Every method not in it is
bounded by the runner.

## 2a. Closing the last frame (research R15)

Tauri commands and one event, not bridge methods: a frame cannot call them.

| Name                                                          | Shape                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `extension_frame_close {frame, keep?}`                        | `keep` defaults to `false` (end everything, as before). With `keep: true`, the last frame of an extension with a backend leaves its keepable activity running. Model jobs of the frame always end. A running invocation of the frame always ends with `cancelled`. |
| `extension_background_activity_list {}`                       | `[{extensionId, extensionName, hasBackend, kind, id, startedAt, keepable}]` of everything the extensions run.                                                                                                                                                      |
| `extension_background_activity_end {extensionId, kind?, id?}` | Ends one item, all items of a kind, or all of the extension, through the registry that owns it. Idempotent.                                                                                                                                                        |
| event `extension-background-activity`                         | `{extensionId, hasBackend, items:[{kind, id, startedAt, keepable}]}` whenever the set of an extension changes. Chooser-authorized file watches and model jobs have `keepable: false`.                                                                              |

A new frame of the same extension does not take kept items over in this phase. Of the peer state only lobbies are
keepable (channels and invitations belong to the frame and end with it). A kept shell does not stall: its output is read
and dropped once no frame listens. A kept item of an extension with no frame still ends when the vault closes.

Disable, update and remove (research R16):

| Name                                                             | Shape                                                                                                                      |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `extension_running_work {extensionId}`                           | `{invocations, userWaiting, kept:[{kind, id}]}`; all zero and empty when nothing runs.                                     |
| `extension_set_enabled`, `extension_remove`, `extension_install` | gain `running?: "wait" \| "end"`. Absent means `end`. `wait` keeps new calls out, lets running calls finish, then applies. |
| `extension_change_escalate {extensionId, changeId}`               | switches only the matching change that waits to `end`; retries for a finished change cannot affect a later change.          |

## 3. Tests this contract implies

- Parity: `NOT_FOR_BACKENDS` equals `["extension_backend_call"]` plus the four `extension_web_socket_*` names and every
  name in it exists in `METHODS`. For every
  name of `METHODS` not in it, `call_as_backend` does not answer `8000`.
- The bypass corpus (SC-003), once through the frame and once through a fixture component: method not in the table,
  foreign table, core table and a forged identity in the payload. Each case has the same outcome both ways, and the
  outcome for a grantable request waits on the user's answer.
- A per-method table run (SC-003): for every method of `METHODS` except those in `NOT_FOR_BACKENDS`, the same request gives
  the same outcome (result, prompt `1004`, denial `1002`, validation error) from the frame and from a fixture component.
- The prompt rule: a fixture that calls a method needing a permission and returns `err`, with the prompt raised and the
  frame receiving `1004`; then a repeat after a granted answer that returns the result; then after a denial that ends
  with `1002`.
- The author rule: a fixture that writes before it asks, to show the write happens twice.
- Recursion is a separate case: a fixture that calls `extension_backend_call` through `host.call` gets `8000` and
  starts nothing; a frame call to the same method starts the requested invocation and is not part of the parity corpus.
- Bounded host calls (SC-011): for a method that blocks on an outside party (a stalled fixture standing in for
  `extension_web_fetch`, one for mail, one for peers), the invocation ends with `timeout` within one second of the
  wall-clock limit while the worker is still running.
- Waiting for the user (FR-028): a fixture dialog answered after longer than the wall-clock limit returns the answer
  and the invocation goes on; a dialog not answered, a frame closed meanwhile, and a cancel each end the call with a
  typed error and withdraw the dialog of haex-vault; a native picker fake that never answers ends at the 300 s bound
  (with a shortened bound in the test) and its late answer is dropped.
- Closing the last frame (FR-029 to FR-032, SC-012): with a shell and a watch started by a component, `extension_frame_close`
  with `keep: false` ends both; with `keep: true` both run and are listed; `extension_background_activity_end` ends them; an
  extension without a backend ignores `keep`; a running invocation of the closing frame ends with `cancelled` either way.
- The end of the session (FR-027, SC-010): with an invocation blocked in a worker, a shell session, a file watch and a
  model job started by a backend, `request_close` plus drain ends all of them, and the drain reports `Drained` within the
  cooperative window.
