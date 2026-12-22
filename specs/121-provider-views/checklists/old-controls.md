# Old controls and where they live now (spec 121, SC-002)

Walked line by line against `DelegateRow.vue`, `ConnectDelegateProvider.vue` and the list part of
`ModelServersView.vue` (all as of `main` before Stage A). "View" = `src/components/settings/provider/`.

| Control, notice or test id (old)                                           | Now                                                                                                   |
| -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Row `settings-row-cli-tool-<vendor>` (title, whole row)                    | List: `ProviderRow.vue` with the same test id, opens the view. View: status row, same id              |
| State line `cli-tool-line-<vendor>` (lead, tail, success tail)             | `ProviderStateLine.vue`, same id, in the list row and in the status row of the view                   |
| Update mark (none before)                                                  | `provider-update-mark-<vendor>` in `ProviderStateLine.vue`                                            |
| Install `cli-tool-install-<vendor>`, size note                             | `StatusSection.vue` (status row), same id; the size is in the state line                              |
| Cancel `cli-tool-cancel-<vendor>`, progress backdrop                       | `StatusSection.vue` (status row), same id, `UiProgress` backdrop                                      |
| Update `cli-tool-update-<vendor>`                                          | `StatusSection.vue` (status row), same id                                                             |
| Revert `cli-tool-revert-<vendor>` with the previous version                | `StatusSection.vue` (status row), same id                                                             |
| Remove `cli-tool-remove-<vendor>` and confirm `cli-tool-remove-confirm-*`  | `StatusSection.vue` (status row), same ids, same `ShadcnAlertDialog`                                  |
| Connect / reconnect `cli-delegate-connect-<vendor>`, disabled when blocked | `StatusSection.vue` (status row), same id, `connectBlocked` from `cliDelegates` capability            |
| "Show sign-in" while connecting                                            | `StatusSection.vue` (status row)                                                                      |
| Refresh models (`settings.cliDelegate.refreshModels`)                      | `ModelsSection.vue`, `cli-delegate-refresh-<vendor>`; offered once connected                          |
| Narrow-width action menu (`cli-tool-actions-*`, `cli-tool-*-menu-*`)       | Dropped on purpose: the view has one column, every action is a button; e2e updated                    |
| Info drawer (`cli-tool-info-*`, `cli-tool-details-*`)                      | Dropped on purpose: notes `cli-tool-note-*` and isolation `cli-tool-isolation-*` are rows             |
| Notes for the version in use `cli-tool-note-<vendor>`                      | `StatusSection.vue`, same id                                                                          |
| Isolation level `cli-tool-isolation-<vendor>`                              | `StatusSection.vue`, same id                                                                          |
| "Approvals unverified" `delegate-approvals-unverified-<vendor>`            | `StatusSection.vue`, same id (a row instead of a paragraph)                                           |
| Email dialog and sign-in dialog                                            | `VendorView.vue` (one per open view, listener filtered by vendor)                                     |
| Not-on-this-device notice                                                  | List and `VendorView.vue` (`SettingsNotOnThisDevice`)                                                 |
| Failed status read still lists the vendors                                 | `ProvidersView.vue` (`statusFailed` and the capability), `VendorView.vue`                             |
| Endpoint rows `model-server-row` (name, URL, model count)                  | `ProvidersView.vue` rows in the same list, same id; view = `ModelServerView.vue` unchanged            |
| Add-endpoint form                                                          | `provider/AddEndpointForm.vue` behind the row "Add provider" (`AddSection.vue`), ids `provider-add-*` |
| Local models row                                                           | `provider-row-local` in the list, opens `/ai/local`                                                   |
