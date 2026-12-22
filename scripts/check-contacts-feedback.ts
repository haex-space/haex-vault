// Part of `pnpm check:contacts`. Issue #1336 (UI-9), rule haex-vault-ui-feedback: no success toast
// where the changed state is already visible. A deleted contact leaves the list, and the decision on
// held-back deletions clears the paused state of the sync view, and an accepted share import opens
// the imported contact, so none of them confirms with a toast.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

for (const file of [
  'src/components/contacts/DeleteDialog.vue',
  'src/components/contacts/MassDeleteDialog.vue',
  'src/components/contacts/ShareImport.vue',
]) {
  test(`${file} shows no success toast`, () => {
    assert.doesNotMatch(readFileSync(file, 'utf8'), /toast\.success\(/)
  })
}
