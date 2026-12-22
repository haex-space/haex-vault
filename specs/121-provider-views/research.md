# Research: One view per provider

Decisions behind [plan.md](./plan.md). Each: decision, reason, what was rejected.

## R1. The menu row is the existing `SettingsRow` with `to`

**Decision**: Build the provider row on `SettingsRow` (`to`, `icon`/`icon-url`, `description` slot). Add one optional slot,
`trailing`, in Stage B for the switch.

**Reason**: `Row.vue` already renders a full-width button with a chevron and, since 023, keeps its height and wraps its control
by container width. `ModelServersView.vue` already uses it for the endpoint rows. The only missing thing is a switch beside
a navigating row: a `<button>` must not contain interactive content, so with `trailing` the row renders the title and the
chevron as one button and the slot as its sibling.

**Rejected**: a new row component (a second layout to keep equal to `SettingsRow`); putting the switch into the view only
(the operator wants it on the row, as in T3 Code).

## R2. One pure function words the state

**Decision**: `src/lib/providers/rowState.ts` takes the facts (CLI status, whether a connection is stored, the sign-in in
progress, the last model read of an endpoint) and returns `{ tone, text key and parameters, updateMark }`. `DelegateRow`'s
`lead`, `tail`, `line` and `notes` are drawn out of it first, with a check that reproduces today's wording.

**Reason**: FR-005 wants the row and the view header to say the same; today the wording lives inside one component and cannot
be checked without a browser. The five tones (ready, warning, error, switched off, neutral) come from T3 Code's
`providerStatus.ts`; haex-vault maps its own states to them (below).

| State                                              | Tone                        |
| -------------------------------------------------- | --------------------------- |
| connected and usable                               | ready                       |
| installed, not signed in                           | warning                     |
| not installed                                      | neutral                     |
| installing                                         | neutral                     |
| needs reinstall, failed read, unsupported platform | error                       |
| update available                                   | ready, with the update mark |
| approvals unverified (096)                         | warning                     |
| switched off (Stage B)                             | switched off                |

**Rejected**: leaving the wording in the component and duplicating it in the view header.

## R3. Per-vendor state moves into `useDelegateVendor(vendor)`

**Decision**: draw the six `reactive<Record<DelegateVendor, …>>` maps, `onConnect`, `onSubmitEmail`, `onSubmitCode`,
`onRefreshModels`, `onRemove` and the connect-progress listener out of `ConnectDelegateProvider.vue` into a composable that
holds one vendor's state. The list asks it for the facts of each vendor; the view calls its actions and renders the dialogs.

**Reason**: the maps are indexed by vendor because one component handled all three; with one view per vendor the natural
shape is state per vendor. The file is 403 lines and cannot take the view's sections too (500-line limit).

**Note**: the connect-progress event listener must exist once per open view and the Abacus cancel-on-close logic
(`watch(signInOpen.abacusai)`, `onBeforeUnmount`) keeps its behavior; the check in `check-cli-tools.ts` that asserts it today
points at the composable afterwards.

## R4. One route, two views

**Decision**: `ai.providers.provider` keeps its path `ai/providers/:providerId`. `ProviderRoute.vue` reads the parameter: one of
the vendor keys of the catalog (`claude`, `codex`, `abacusai`) opens `VendorView`; anything else opens `ModelServerView`.

**Reason**: the registry maps one component per location and `:providerId` is already a free string. A vendor that is not yet
connected has no stored provider id, so the key is the only thing the route can carry (FR-026). A UUID cannot collide with a
vendor key.

**Rejected**: a second location `ai.providers.vendor` (the settings search, `wm.app.open` and the tab history would need a
second entry for the same page).

## R5. Provider settings exist independently of a connection row (Stage B)

**Decision**: migration `0080_provider_settings` adds a CRDT-synced `provider_settings` table keyed by `provider_key`, with
`enabled INTEGER NOT NULL DEFAULT 1` and nullable `display_name`. CLI keys are `cli:<vendor>` and exist before sign-in;
endpoint keys are `endpoint:<provider-id>`. Existing provider rows are backfilled. The shown name is the override or the
localized vendor/endpoint default.

**Reason**: provider settings apply to every listed CLI vendor before it has a connection row, so `providers` cannot be the
source of truth. A stable key also lets sign-out preserve the setting and allows the switch to filter every provider list.

**Risk**: migration numbers collide across open branches (an earlier note: a vault "newer than the build" after a migration from
an unmerged branch). Take `0080` only at merge time of Stage B and re-check the highest number on `main` then.

**Rejected**: columns on `providers` (there is no row before a CLI vendor connects); reusing `name` (loses the default).

## R6. Models: hidden and added (Stage E, decided)

**Decision**: hidden models are one vault preference per provider, `providers.hidden_models.<providerId>` (JSON list of model
ids, as `chat.model.favorites`); a refresh replaces the `models` rows, so a hidden model that is no longer listed stays
recorded as hidden. Added models are `models` rows with `source_kind = 'user_added'` (a new value of an existing text column,
so **no migration and no `models.user_added` column**); `replace_provider_models` skips them when it deletes models the
provider no longer lists. A listed identifier that is added again is refused.

**Where hidden models are filtered** (every call site by grep): the picker inventory (`useModelInventory`), and in Rust
`model_jobs::candidates::job_models`, the one list behind extension grants, the grant lists of the settings and the agents'
jobs. Not filtered on purpose: `load_api_key_model` and the capability lookups (a chat that already uses a hidden model keeps
working, FR-021) and the agent-profile page (083), where a person moves models between profiles.

**Rejected**: a `hidden` column on `models` (a refresh would have to carry it over and could not keep it for a model that is
no longer listed); a table of its own (a CRDT table and a migration for a list of ids).

## R7. The seam for spec 122

`rowState` already receives `untested` and `outdated` (both exist on `CliToolStatus` today) and `latestListedVersion`. Spec 122
adds the ratings "newer than tested", "below minimum" and "blocked" as more inputs and more states of the same function and
the same check; it does not add a second mapping. Stage A renders only what the status already carries.

## R8. What Stage A does not need

No migration, no Rust, no new Tauri command, no change to the catalog actions: every control of the old row already calls an
existing action or `useCliTools` method. That is why Stage A is shippable alone and why the operator can see it live without a
backend change.

## R9. Test ids

`cli-tools-install` and `cli-tools-update` find controls by `settings-row-cli-tool-*`, `cli-tool-install-*`,
`cli-tool-update-*`, `cli-tool-revert-*`, `cli-tool-remove-*`, `cli-tool-line-*`, `cli-tool-info-*` and
`cli-delegate-connect-*`. The view keeps the same ids on the same controls (they move, they are not renamed), and the row of the
list keeps `settings-row-cli-tool-<vendor>` and `cli-tool-line-<vendor>`, so the scenarios change only in how they reach
the control (open the row first).
