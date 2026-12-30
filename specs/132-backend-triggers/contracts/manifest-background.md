# Contract: manifest (`haex-bundle`, vault-sdk)

```json
{
  "backend": {
    "component": "backend/backend.wasm",
    "world": "haex:backend@0.1.0",
    "background": true
  },
  "tools": [
    { "name": "fetch", "backend": true, "...": "the other keys of spec 018" }
  ]
}
```

- `backend.background`: boolean, optional, default false.
- `tools[].backend`: boolean, optional, default false. `true` without a `backend` block is refused.
- Anything else than a boolean is refused.

## Invocations of the component

| Run        | `invocation`                                               |
| ---------- | ---------------------------------------------------------- |
| background | `{"kind":"background","name":"background","payload":null}` |
| tool       | `{"kind":"tool","name":"<tool>","payload":<arguments>}`    |

Before a tool run starts the component, haex-vault checks the arguments against the tool's `inputSchema` (required
arguments, types, allowed values). Arguments that do not fit are answered to the agent as a tool error and no component
starts.

The `ok` value of a tool run is JSON; a string is given to the agent as it is, anything else as JSON text. The `ok` value of a
background run is ignored.
