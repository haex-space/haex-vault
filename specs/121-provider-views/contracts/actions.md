# Catalog actions and commands

## Stage A

None added. Existing, unchanged: `settings.delegate.refreshModels`, `connectProvider`, `submitCode`, `remove`; commands
`cli_tools_status`, `cli_tools_install`, `cli_tools_revert`, `cli_tools_remove`, `cli_tools_cancel`, `list_providers`,
`list_provider_models`, `connect_cli_delegate`, `submit_cli_delegate_code`, `cancel_cli_delegate_connect`,
`cli_delegate_unverified_approvals`.

## Later stages (file `src/lib/actions/settingsProviderActions.ts`, classification as in spec 121 US6)

| Action                                                                | Stage | Scope             | Effect           |
| --------------------------------------------------------------------- | ----- | ----------------- | ---------------- |
| `settings.provider.setEnabled` `{ providerId, enabled }`              | B     | `settings.models` | write            |
| `settings.provider.setDisplayName` `{ providerId, displayName }`      | B     | `settings.models` | write            |
| `settings.provider.signOut` `{ vendor }`                              | C     | `guardrails`      | write, user only |
| `settings.provider.setConnection` `{ providerId, baseUrl?, apiKey? }` | D     | `guardrails`      | write, user only |
| `settings.provider.setModelHidden` `{ providerId, modelId, hidden }`  | E     | `settings.models` | write            |
| `settings.provider.addModel` / `removeModel`                          | E     | `settings.models` | write            |

The existing `settings.servers.*` actions are reused for endpoint add and remove; `settings.delegate.*` for connect and remove.
