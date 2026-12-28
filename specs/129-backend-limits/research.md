# Research: Limits of an extension's backend per device

## R1. Where the effective value is decided

**Decision.** One function, `backend::effective::resolve_bounds`, called by `backend::call` once per call, builds the `RunBounds`
of that call. Order: own value of this device, else the confirmed request, else the default; the run time in the range 1 s to
1 h; the memory capped by the ceiling. A value that cannot be read, or is out of range, is the default (FR-009).

**Why there.** The bounds are already one struct passed into every function that enforces them (`limits.rs` header), so a call
that resolves them at its start keeps them for its whole life (FR-008) without any change in `invoke.rs`, `gate.rs` or the
scheduler. A development frame takes its request from `dev_source::declared` and has no stored values.

**Alternatives.** Resolving inside `invoke::run_for_frame`: it would run after the queue wait, so the queue wait would use other
bounds than the run. Resolving in each enforcer: five places that could disagree.

## R2. The memory ceiling

**Decision.** `ceiling = clamp(total_ram / 2 / running_device, DEFAULT.memory, 4 GiB)` with `running_device = 4`
(`QueueBounds::DEFAULT`). Total memory comes from `hardware::total_ram_bytes()` once per process (`OnceLock`), not from
`hardware::probe()`, which also asks `nvidia-smi` on CUDA builds; a total of 0 gives the default. 4 GiB is the size of a 32-bit WebAssembly memory, so no value above it could be used.

| Device memory   | Ceiling per call |
| --------------- | ---------------- |
| 2 GiB           | 256 MiB          |
| 4 GiB           | 512 MiB          |
| 8 GiB           | 1 GiB            |
| 16 GiB          | 2 GiB            |
| 32 GiB and more | 4 GiB            |

**Why the half.** The design of 2026-12-04 uses 50 % of the device's total memory for all backends together. With at most four
calls at a time, a quarter of that per call keeps the sum at half. It is the total, not the free memory, because free memory
moves and the bound should not.

**Alternatives.** Free memory: unstable. A fixed number: wrong on a phone or a workstation.

## R3. Run time without a ceiling, and computation

**Decision.** The run time has the range 1 s to 1 h for a request and for an own value. Fuel is `FUEL_PER_SECOND` (1e9) times
the run time in seconds: spec 110's `fuel` of 1e10 for 10 s is the same rate. `backend.resources.fuel` stays accepted and is
ignored (Clarification 2026-12-28).

**Why 1e9.** Spec 110 measured its default pair (research R5 of that spec) so that fuel and wall clock end a compute loop at
about the same time. Keeping the rate keeps that measurement valid for every run time.

**Consequence.** A call at the default now may compute 60 s instead of 10 s. A long call holds one of four places (spec Edge Cases).

## R4. Where the values live

**Decision.** One CRDT-synced table `extension_backend_limits(extension_id, vault_device_uuid, wall_clock_ms, memory_mib)`,
keyed by an `id` derived from extension and device (haex-crdt wants one key column that is no foreign key), both values nullable. A row with a real device is the user's own value for
that device. The row with the nil device (ADR-0001's sentinel) is the request the user confirmed, valid vault-wide.

**Why.** It follows ADR-0001 as the earlier per-device tables do, needs no second table, and a copied vault file carries no
foreign own values that apply (the copy has another device id). The existing `extension_limits` table is vault-wide and
holds the SQL limits, so it cannot hold per-device values and is left alone.

**Alternatives.** Columns on `extension_limits`: vault-wide, wrong for own values. Two tables: one more migration and sync
entry for a few rows. Reading the confirmed request from the stored manifest: then an update would silently change it, which
is what FR-003 forbids.

## R5. Confirming an update

**Decision.** `InstallPreview.backend` carries the request, the effective values on this device and `raises`: the request is
above the confirmed one in either value; each value is compared on its own, with the default only where none was confirmed for
that value. `install` refuses with
`backend_resources_not_confirmed` when `raises` and the existing `confirmed` flag is false, and writes the new confirmed request
in the write that stores the bundle. A first install confirms by installing. A lower request is written without a question.

**Why the existing flag.** It already means "the user ticked the warnings the dialog showed" for a downgrade and for a
replacement; the dialog already has the checkbox and the install already refuses without it.

## R6. The range check at install

**Decision.** A request below 1 s or above 1 h is refused with `backend_resources_out_of_range`, naming the key, in
`install_check::check`, which already refuses a world and a component the host cannot use. The format crate checks only that a
value is a positive integer and the pin of `haex-bundle` is not changed.

**Why not in the SDK.** The range is this host's policy. Another host may allow more.

## R7. The log

**Decision.** `call_with` adds `limit` and `value` to the metadata of the log entry for `timeout`, `out_of_memory` and
`out_of_cpu`, using the bounds it ran with.

## R8. Tests that need a real limit

Run time and memory: the fixtures `forever` and `grow` against short bounds. The ceiling formula:
a pure function over a total, tested with the table above. Resolution order: a vault with each combination of own value,
confirmed request and none. Sync: two devices of one vault with different own values give different effective values.
