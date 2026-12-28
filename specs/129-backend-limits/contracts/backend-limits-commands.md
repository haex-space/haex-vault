# Commands: backend limits in the settings

Only haex-vault's own window calls them. They are not on the allowlist of the extension bridge (FR-017).

## `extension_backend_limits_get(extensionId) -> BackendLimitsView`

```text
{ hasBackend: bool,
  request:   { wallClockMs?: number, memoryMib?: number },   // what the manifest asks, as confirmed
  own:       { wallClockMs?: number, memoryMib?: number },   // this device
  effective: { wallClockMs: number, memoryMib: number },
  range:     { wallClockMs: [1000, 3600000], memoryMib: [16, <ceiling>] },
  memoryCeilingMib: number,
  throttled: bool }                                          // memory requested or set is above the ceiling
```

Refuses an extension that is not installed (`ExtensionNotFound`). `hasBackend: false`: the other fields are empty and the
settings hide the group.

## `extension_backend_limits_set(extensionId, { wallClockMs?, memoryMib? })`

Sets the given values for this device. A value outside `range` is refused with `InvalidInput` naming the field
(`limit wallClockMs out of bounds`) and nothing is written. Calls that run keep their bounds.

## `extension_backend_limits_reset(extensionId, field?: "wallClockMs" | "memoryMib")`

Deletes the own value of this device; without `field`, both. The confirmed request or the default applies again.
