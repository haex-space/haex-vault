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

## Stage B: `provider_settings`

| Column         | Type             | Default | Meaning                                                                                               |
| -------------- | ---------------- | ------- | ----------------------------------------------------------------------------------------------------- |
| `provider_key` | TEXT PRIMARY KEY | —       | `cli:<vendor>` before or after connection; `endpoint:<provider-id>` for an OpenAI-compatible endpoint |
| `enabled`      | INTEGER NOT NULL | 1       | 0 = not offered to the chat, picker, extension grants, agent lists; not started or contacted          |
| `display_name` | TEXT NULL        | NULL    | override of the vendor or endpoint name; NULL or empty means the default                              |

The table is CRDT-synced. A settings row exists for every listed CLI vendor before it connects, so its switch and display name
work without a `providers` row. Endpoint settings use the endpoint's stable provider id. Existing provider connections are
backfilled during migration.

State: `enabled` 1 to 0 and back, no other transition; nothing else changes on a switch (credentials, models, grants and profile
membership are kept, FR-013).

## Stage C

No new stored field. "Sign out" sets the provider row's `credentials` to NULL (a connected row has `Some`, Abacus AI an empty
marker), deletes Abacus AI's password-manager entry, and removes the row's cached `models` and everything that names one of them (FR-019, the same routine as removing a
provider: grants, default model, profile membership, favorites); the row, its id and the program stay.
The tools keep no sign-in file of their own (a fresh configuration folder per run), so no file is deleted. A connect writes the
credentials into the same row again.

## Stage E (decided, see research R6)

| Where                                                           | Field                        | Meaning                                                                                                                                                             |
| --------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| preference `providers.hidden_models.<providerId>` (vault scope) | JSON list of model ids       | models hidden from every offer; kept when a refresh no longer lists them; the preference is removed when the list empties and when the provider is removed (FR-019) |
| `models.source_kind`                                            | TEXT, new value `user_added` | a model the person added; a refresh keeps these rows; no new column and no migration                                                                                |

The model id of an added model is `<providerId>:<identifier>`, as for a listed one, so a model the provider lists later takes
the row over (the refresh rewrites it as `provider`). The payload of `list_provider_models` gains `hidden` and `userAdded`.
