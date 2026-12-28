# UI contract: list, view, route

## Route

`ai.providers` → the list. `ai.providers.provider` with parameter `providerId` → `ProviderRoute.vue`:
`claude | codex | abacusai` opens the vendor view, anything else is an endpoint's provider id and opens `ModelServerView`.
The back arrow returns to the list (the existing `back` of the settings registry).

## List (`ProvidersView`)

One `SettingsGroup`, rows in this order: the vendors this device can run (catalog order), the endpoints (by name), the local
models row. On a device that cannot run CLI delegates (`capabilities.cliDelegates === false`) the vendor rows are not listed and
`SettingsNotOnThisDevice` stands above the group.

A row (`SettingsProviderRow`): icon, title, one state line (tone dot plus text), the update mark when `updateMark`, chevron.
Test ids: `settings-row-cli-tool-<vendor>` and `cli-tool-line-<vendor>` as today; `model-server-row` for an endpoint.
A row never carries an action button.

## Vendor view (`VendorView`)

Amended to the shipped view (FR-007 and FR-010, operator 2026-12-17 and 2026-12-22, commits `5ef3cf26c`, `962a88ad0`).
The view has no header of its own: the name labels the Status group and the version stands in the state line. The "Check for
update" action of FR-007 (spec 122) is not built.

1. **Status**, a group labelled with the provider's name:
   - the **Status** row with the state line and every action on the provider as an icon button: install (with progress
     and cancel while installing), update or go back, show sign-in or connect, sign out, remove program and connection,
     and the on/off switch of a stored provider. Sign out and remove ask first. There is no reconnect: that is sign out,
     then connect;
   - the **Environment** row ("This device", read-only);
   - the display name row of a stored provider;
   - the standing notes, the isolation level (`isolationKey`) and the approvals-unverified notice.
2. **Models**: the model list with its switches and refresh; while not connected, a row saying that the models need a
   connection.

The sign-in dialogs belong to the view; the not-on-this-device notice stands above the groups.

Test ids move with their controls: `cli-tool-install-<vendor>`, `cli-tool-cancel-<vendor>`, `cli-tool-update-<vendor>`,
`cli-tool-revert-<vendor>`, `cli-tool-remove-<vendor>`, `cli-delegate-connect-<vendor>`,
`cli-delegate-sign-out-<vendor>`, `delegate-approvals-unverified-<vendor>`.

## Feedback

A failed action is `toast.error` with the fixed ids the code uses today (`cli-tool-remove-<vendor>`, install ids from
`useCliTools`). No success text. A remove asks first and says: the program and the connection of this vendor in this vault are
deleted.

## Compact window

One column; the view's sections stack; every action is reachable without hover; the list row keeps its height (container
queries of `Row.vue`).
