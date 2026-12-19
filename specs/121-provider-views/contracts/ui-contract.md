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

Header: icon, name, installed version (and, from spec 122, its rating). Sections in this order:

1. **Status**: the state line of the row in full, the standing notes (unconfirmed update with the way back, outdated, untested,
   approvals unverified), the isolation level (`isolationKey`), the not-on-this-device notice.
2. **Setup**: Environment ("This device", read-only); Runtime: install with size, progress and cancel while installing,
   update, go back, remove program and connection (confirmation dialog stating scope).
3. **Account**: connect or reconnect, show sign-in while one is running, the two sign-in dialogs.
4. **Models**: the count and "Refresh models" (the list with switches arrives in Stage E).

Test ids move with their controls: `cli-tool-install-<vendor>`, `cli-tool-cancel-<vendor>`, `cli-tool-update-<vendor>`,
`cli-tool-revert-<vendor>`, `cli-tool-remove-<vendor>`, `cli-tool-info-<vendor>`, `cli-delegate-connect-<vendor>`,
`delegate-approvals-unverified-<vendor>`.

## Feedback

A failed action is `toast.error` with the fixed ids the code uses today (`cli-tool-remove-<vendor>`, install ids from
`useCliTools`). No success text. A remove asks first and says: the program and the connection of this vendor in this vault are
deleted.

## Compact window

One column; the view's sections stack; every action is reachable without hover; the list row keeps its height (container
queries of `Row.vue`).
