// Part of `pnpm check:passwords`. Issue #1336 (UI-9), rule haex-vault-ui-feedback: no success toast
// where the changed state is already visible. Restoring an earlier state switches to the details,
// which show the restored values; only skipped attachments are worth a toast.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

test('restoring an earlier state shows no success toast', () => {
  assert.doesNotMatch(
    readFileSync('src/components/passwords/HistoryTab.vue', 'utf8'),
    /toast\.success\(/,
  )
})
