import { invoke } from '@tauri-apps/api/core'
import { startable, usable } from '~/lib/cli-tools'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/** What the model list asks the backend about the subscription vendors. */
export const delegateQuestions = {
  /** Which tools the vault can start (spec 094). */
  cliToolInstalled: async () => {
    const tools = await invoke<CliToolStatus[]>('cli_tools_status')
    return Object.fromEntries(tools.map((tool) => [tool.vendor, usable(tool)]))
  },
  /** The vendors whose installed version is blocked or too old to start (spec 122 FR-011). */
  cliToolRefused: async () => {
    const tools = await invoke<CliToolStatus[]>('cli_tools_status')
    return tools
      .filter((tool) => usable(tool) && !startable(tool.rating))
      .map((tool) => tool.vendor)
  },
  /** The vendors held back under the agent profile (spec 096 FR-010, spec 122). */
  approvalsUnverified: () =>
    invoke<string[]>('cli_delegate_unverified_approvals'),
}
