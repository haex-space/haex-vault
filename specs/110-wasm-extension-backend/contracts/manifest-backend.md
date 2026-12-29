# Contract: the `backend` block of the manifest

Applies to `haextension/manifest.json` of a `haextension-bundle/2` bundle. Spec 110, research R10. The shape is checked
by `haex-bundle` (vault-sdk), which both the `haex` tool and haex-vault use; whether the component is valid and fits the
world is checked by haex-vault at install.

## Block

```json
{
  "backend": {
    "component": "backend/backend.wasm",
    "world": "haex:backend@0.1.0",
    "resources": { "wallClockMs": 5000, "memoryMiB": 128, "fuel": 2000000000 }
  }
}
```

- `component`, `world`: required. `resources`: optional.
- Unknown keys in `backend` or in `resources` refuse the manifest (FR-002).
- Absent or `null`: no backend. Nothing else about the extension changes (FR-022).
- The component file is an ordinary entry of the bundle: its size and SHA-256 are in `signature.json`, it counts toward
  the bundle limits (`ENTRY_BYTES` 25 MiB, `TOTAL_BYTES` 64 MiB), and the signature covers it. A changed component is a
  `file_mismatch` at install and at every start (FR-004, SC-007).
- In developer mode the component is the file `public/<component>` of the project folder, read again on every call
  (research R6, issue #1621).

## Refusals

Kinds are the error kinds the format already uses where one fits, and two of haex-vault's own for the component.

| Condition                                                                                                                                                       | Where checked | Kind                                 | Path / detail               |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ------------------------------------ | --------------------------- |
| `backend` is not an object, a key is unknown, a type is wrong                                                                                                   | `haex-bundle` | `manifest_invalid`                   | `haextension/manifest.json` |
| `component` is not a valid bundle path or does not end `.wasm`                                                                                                  | `haex-bundle` | `manifest_invalid`                   | the path                    |
| `component` is not a file of the bundle                                                                                                                         | `haex-bundle` | `manifest_invalid`                   | the path                    |
| `world` does not match the pattern                                                                                                                              | `haex-bundle` | `manifest_invalid`                   |                             |
| `resources` value is not a positive integer                                                                                                                     | `haex-bundle` | `manifest_invalid`                   | the key                     |
| `world` is well formed but the host does not list it                                                                                                            | haex-vault    | `backend_world_unsupported`          | the world string            |
| the file is not a valid component, or does not compile                                                                                                          | haex-vault    | `backend_component_invalid`          | the path                    |
| the component does not fit the world (missing or mistyped export, an import the world does not provide, such as the `wasi:` imports of a `wasm32-wasip2` build) | haex-vault    | `backend_component_invalid`          | the path                    |
| the stored bytes no longer match the signed hash (on start)                                                                                                     | existing      | `file_mismatch` / `signature_failed` | the path                    |

The error's `path` is the manifest's, as for every manifest rule of the format; the component's own path is in the message.

`backend_world_unsupported` and `backend_component_invalid` join `BundleRejection` as haex-vault's own kinds, next to
`forbidden_permission`; the install dialog names the kind and the path as it does today.

## Resource request

The permission dialog shows the request, and confirming the install makes it take effect for every own device; an update
that asks for more is confirmed again, and the user can set other values per device (spec 129). `wallClockMs` lies
between 1000 and 3600000, otherwise haex-vault refuses the bundle with `backend_resources_out_of_range` and the key.
`memoryMiB` is capped by each device's ceiling. `fuel` is accepted and has no effect: computation follows the run time.

## Compatibility

A bundle with a `backend` block opened by a haex-vault that predates this feature installs without a backend: the
format ignores unknown top-level fields. The extension then behaves as one without a backend (its frame gets
`no_backend`). The vault-sdk release that adds the check is the first that can produce such a bundle with a signature.
