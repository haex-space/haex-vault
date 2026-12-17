# Data model: One view per provider

Stage A changes no stored data. Stages B and E add the fields below; they are listed here so the later stages have one place.

## Frontend value types (Stage A)

**ProviderListItem** (built in the list, never stored)

| Field   | Meaning                                                                                              |
| ------- | ---------------------------------------------------------------------------------------------------- |
| `key`   | a vendor key (`claude`, `codex`, `abacusai`) or an endpoint's provider id; it is the route parameter |
| `kind`  | `vendor` or `endpoint`                                                                               |
| `title` | the shown name                                                                                       |
| `icon`  | from `providerIcon(vendor, name)`                                                                    |
| `state` | the result of `rowState` (below)                                                                     |

**RowState** (`src/lib/providers/rowState.ts`)

| Field        | Meaning                                                                                    |
| ------------ | ------------------------------------------------------------------------------------------ |
| `tone`       | `ready`, `warning`, `error`, `off`, `neutral`                                              |
| `lead`       | the first part of the line (a text key and its parameters)                                 |
| `tail`       | the second part (signed in or not), or none                                                |
| `updateMark` | whether a newer installable version is known                                               |
| `notes`      | standing lines for the view (unconfirmed update, outdated, untested, approvals unverified) |

Inputs of `rowState`: the `CliToolStatus` of the vendor or none, whether a connection is stored, whether a sign-in is running,
the approvals-unverified list, and for an endpoint the model count and the last read's outcome.

**Vendor view state** (`useDelegateVendor(vendor)`): `connecting`, `submitting`, `awaitingCode`, `progressUrl`, `progressCode`,
`codeInput`, `refreshing`, `signInOpen`, `emailOpen`, `emailInput`, `removing`; the provider row if one is stored. The same
fields as the six maps today, for one vendor.

## Stage B: `providers`

| Column         | Type             | Default | Meaning                                                                                      |
| -------------- | ---------------- | ------- | -------------------------------------------------------------------------------------------- |
| `enabled`      | INTEGER NOT NULL | 1       | 0 = not offered to the chat, picker, extension grants, agent lists; not started or contacted |
| `display_name` | TEXT NULL        | NULL    | override of `name`; NULL or empty means `name`                                               |

State: `enabled` 1 to 0 and back, no other transition; nothing else changes on a switch (credentials, models, grants and profile
membership are kept, FR-013).

## Stage C

No stored field. "Sign out" deletes the provider row's connection (the row, as `settings.delegate.remove` does for the
connection) and clears the vendor's sign-in files inside the vault's home folder; the program stays.

## Stage E (direction, see research R6)

| Where                                                           | Field                      | Meaning                                                                 |
| --------------------------------------------------------------- | -------------------------- | ----------------------------------------------------------------------- |
| preference `providers.hidden_models.<providerId>` (vault scope) | JSON list of model ids     | models hidden from the picker; kept when a refresh no longer lists them |
| `models.user_added`                                             | INTEGER NOT NULL DEFAULT 0 | 1 for a model the person added; a refresh keeps these rows              |
