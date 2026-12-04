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

1. The method name is looked up in `BACKEND_METHODS` (below). Not in the list: `8000` not supported, as for an unknown
   method. `extension_backend_call` is never in the list (FR-024).
2. Otherwise `dispatch::call` runs it with the `CallContext` of the frame that started the invocation, so the enabled
   check, every permission check, the two-layer SQL check and the permission prompt are the ones the frame gets
   (FR-009, FR-011, FR-012). Identity is that session's `extension_id` and nothing the component sends (FR-013).
3. After the call returns, the host checks the deadline and the cancel flag (research R2) and traps if either says stop.
4. A refusal or a failed host call is written to the extension's log with its class (FR-021).

### `BACKEND_METHODS` in phase 1

| Area     | Methods                                                                                                                            |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| database | `extension_database_query`, `extension_database_execute`, `extension_database_transaction`, `extension_permissions_check_database` |
| storage  | `extension_web_storage_get_item`, `_set_item`, `_remove_item`, `_clear`, `_keys`                                                   |
| logging  | `extension_logging_write`, `extension_logging_read`                                                                                |
| context  | `extension_get_info`, `extension_context_get`                                                                                      |

Criteria for adding one: no window of its own, no effect on the frame (header, tab attention, events to the session), no
resource that outlives the call (watch, shell, mail watch, peers), nothing that returns secrets of the vault's own
services. Adding is one line in `bridge/backend_methods.rs` and one test case; it is reviewed like any bridge change.

## 3. Tests this contract implies

- A table test: every name in `BACKEND_METHODS` exists in `METHODS`; `extension_backend_call` is absent.
- The bypass corpus (SC-003), once through the frame and once through a fixture component: method not on the list,
  foreign table, core table, a method that opens a window, a forged identity in the payload. Same outcome both ways, and
  the outcome for a grantable request waits on the user's answer.
- The prompt rule: a fixture that calls a method needing a permission and returns `err`, with the prompt raised and the
  frame receiving `1004`; then a repeat after a granted answer that returns the result; then after a denial that ends
  with `1002`.
- The author rule: a fixture that writes before it asks, to show the write happens twice.
- Recursion: a fixture that calls `extension_backend_call` through `host.call` gets `8000` and starts nothing.
