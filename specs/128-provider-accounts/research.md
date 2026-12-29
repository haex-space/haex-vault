# Research: Several accounts per provider

## R1. A sign-in names its target

**Finding**: `write_delegate_provider` looks the row up by vendor and overwrites it. A Claude sign-in finishes in one of two
places (a code typed by the person, or a watcher that sees the browser finish), so the target must be known to both.

**Decision**: `connect_cli_delegate` takes an optional `providerId`. Without it the sign-in is for a new account. The target is
stored with the running sign-in and both ends read it from there; `submit_cli_delegate_code` no longer takes a name.

- The row of a new account is inserted only when the credential has arrived, so a failed sign-in leaves nothing (FR-003).
- If the given account was removed while the sign-in ran, the sign-in fails. It does not create a new account.
- One sign-in per vendor at a time. A second one is refused with `delegate.signin_running: <vendor>`. Today a second Claude or
  Abacus sign-in replaces the first. `cancel_cli_delegate_connect` therefore ends the sign-in of all three vendors. The view
  keeps an open Claude Code or Codex sign-in and offers to show its dialog again, as today, so closing that dialog does not
  cancel; the Abacus dialog cancels, as today.

**Rejected**: creating the row first and filling it later (a crash or a closed vault leaves an empty account, and it syncs).

## R2. The Abacus credential names its account

**Finding**: the entry is found by the tag `haex-delegate-abacusai` and the field `device` (`vault`); the newest wins. With two
accounts the last one signed in would serve both. The row's `credentials` is an empty marker.

**Decision**: a new custom field `account` holds the provider id, and each row written by this version holds the marker `own`.
A read for an account uses:

1. the entry whose `account` is this provider;
2. for a row with the **empty** marker only, an entry without `account`; if both exist, the newer one.

An entry without `account` names nobody, so it is used only if the vendor has exactly **one** row with the empty marker. If
there are several (two devices with the present version connected before they synced), none of them uses it: they are "not
connected" until the person signs one in again or removes all but one (FR-004). A row marked `own` whose entry has not synced
yet is "not connected" and never borrows another entry.

The first account keeps `device = vault`, so a device with an older version can still use it. Every further account writes its
provider id into `device`, which the older version neither reads as its own nor deletes when it saves.

Nothing is converted when the vault is opened: the first new sign-in of an account writes the new form (FR-005, SC-003).

**Rejected**:

- _Rewriting old entries at open_: two devices would do it at the same time, and an older device would write the old form again.
- _The entry's id in the row_: spec 096 decided that no row names an entry, so none can point at a wrong one.
- _Moving Claude and Codex into the password manager too_: their credential is in the row and so already belongs to one account.

## R3. Sign out, remove, remove the program

**Finding**: `sign_out_in` clears every row of the vendor. `settings.delegate.remove` deletes the program and then the first row
it finds.

**Decision**: sign out and remove take a provider id. Removing the program becomes the action `settings.delegate.removeProgram`
and touches no account. Its question lists the vendor's accounts by name.

The lock stays per vendor: it is held for two short writes, so a finer one gains nothing.

## R4. Which account is running

**Finding**: sign out is refused while the vendor's program runs, counted per program folder in `cli_tools/uses.rs`. US3
scenario 4 needs the count per account.

**Decision**: the lease of a run carries the provider id, when it has one. Updating, reverting and removing the program still
ask for the vendor as a whole; sign out and remove ask for the account.

**Parallel runs** need no work: every run has a configuration folder of its own (094 FR-011) and gets the credential of its row.
A test proves it (SC-001).

## R5. The number of an unnamed account

**Finding**: `providers.name` stores the name given at sign-in, and `display_name` what the person typed. The settings ignore
`name` for a vendor and show the vendor's label.

**Decision**: the number is part of `name`. On insert the backend takes the requested name; if another account of the vendor
has it, it appends the next number above the highest in use: "Claude Code", "Claude Code 2", "Claude Code 3". The
settings show `ProviderPayload.name`, as the picker already does.

Two devices can insert the same name before they sync. A pure function over the rows, ordered by `created_at` and then id, gives
the later one the next number. `list_providers` applies it to what it returns, and the result is stored at the next open and
before an account is removed. Every device computes the same result from the same rows, so the stored values agree.

**Rejected**: a number computed from the position only (it changes when an account is removed, FR-010); a new column (a
migration for something `name` can hold).

## R6. Routes

**Decision**: `ai.providers.provider` keeps its one parameter.

- A provider id opens that account.
- A vendor key opens the vendor without an account: install the program and sign in. After the sign-in the view is replaced by
  that of the new account. If the vendor already has accounts this is the page for another one.

The list shows one row per account, and one vendor row for a vendor without an account, as today. The state of an open sign-in
(`delegate-sign-in:<vendor>`) stays per vendor, since only one can run, and gains its target.

## R7. The account in an error

**Finding**: Abacus errors have the form `delegate.<code>: <vendor>` and the frontend words them with the vendor's label.

**Decision**: the errors of a run append the provider id as the detail (`delegate.not_connected: abacusai: <provider id>`), and
the frontend looks up its name; without a match it uses the vendor's label. The errors of a sign-in stay as they are. "Usage
limit" messages come from the programs as text and are shown unchanged; the message already stands under a model of the account.
