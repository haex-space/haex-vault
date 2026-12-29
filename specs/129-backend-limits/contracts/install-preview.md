# Install preview: the backend view

`InstallPreview` gets `backend?: BackendRequestView`, present when the manifest has a `backend` block with a request.

```text
BackendRequestView { wallClockMs?: number, memoryMib?: number,   // the request
                     effective: { wallClockMs: number, memoryMib: number },   // what the request gives on this device, without an own value
                     aboveDefault: bool,       // either value is above 60 s or 64 MiB
                     throttled: bool,          // memory is above this device's ceiling
                     raises: bool }            // an update asks for more than was confirmed
```

`install` refuses with the reason `backend_resources_not_confirmed` when `raises` is true and `confirmed` is false. A request
outside 1 s to 1 h is refused with the rejection `backend_resources_out_of_range` (path: the key).
