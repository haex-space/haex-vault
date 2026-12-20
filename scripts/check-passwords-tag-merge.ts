// Run with `pnpm check:passwords`. Issue #1336 (UI-1), rule haex-vault-ui-feedback: when the agent
// profiles of two tags cannot be read, the merge dialog says so in a toast only, not again in a
// line inside the dialog.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

test('the tag merge dialog shows unreadable agent profiles only as a toast', () => {
  const dialog = readFileSync(
    'src/components/passwords/TagMergeDialog.vue',
    'utf8',
  )
  const [script = '', markup = ''] = dialog.split('<template>')
  assert.match(
    script,
    /toast\.error\(t\('passwords\.tags\.mergeAgentsUnavailable'\)/,
  )
  assert.doesNotMatch(markup, /mergeAgentsUnavailable/)
})
