// The ids the Rust executors of the native actions serve (ADR 0011), read from their sources for
// `check-agent-actions.ts`. Node type stripping: relative `.ts` imports.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

/** The ids of the Rust executors of the native actions (`FILE_ACTION_IDS`, `SHARE_ACTION_IDS`,
 * `CONTACT_ACTION_IDS`, …). */
export function nativeExecutorIds(): string[] {
  const ids = (file: string, name: string) => {
    const source = readFileSync(
      new URL(`../../src-tauri/src/${file}`, import.meta.url),
      'utf8',
    )
    const list = new RegExp(`${name}: &\\[&str\\] = &\\[([^\\]]*)\\]`).exec(
      source,
    )?.[1]
    assert.ok(list, `${name} not found`)
    return [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1] ?? '')
  }
  return [
    ...ids('files/agent/exec.rs', 'FILE_ACTION_IDS'),
    ...ids('files/agent/shares.rs', 'SHARE_ACTION_IDS'),
    ...ids('contacts/agent_actions.rs', 'CONTACT_ACTION_IDS'),
    ...ids('passwords/agent_actions.rs', 'PASSWORD_ACTION_IDS'),
    ...ids('contacts/agent_share.rs', 'SHARE_ACTION_IDS'),
    ...ids('file_sync/agent.rs', 'SYNC_RULE_ACTION_IDS'),
    ...ids('agent_browser/executor_ids.rs', 'BROWSER_ACTION_IDS'),
    ...ids('agent_memory/executor.rs', 'MEMORY_ACTION_IDS'),
    ...ids('brain/tools.rs', 'BRAIN_ACTION_IDS'),
    ...ids('desktop/look/executor.rs', 'DESKTOP_ACTION_IDS'),
  ]
}
