// Run with `pnpm check:chat-state`. Issue #1336 (UI-10), `DESIGN.md`: an attachment the model cannot
// take is marked by an icon and its reason for screen readers, not by its colour alone.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

test('an attachment the model cannot take shows an icon and says why', () => {
  const list = readFileSync(
    'src/components/chat/ComposerAttachmentList.vue',
    'utf8',
  )
  assert.match(
    list,
    /v-if="!attachment\.info\.usable"[\s\S]*?name="lucide:circle-alert"/,
  )
  assert.match(list, /class="sr-only"[^>]*>\{\{\s*attachment\.info\.reason/)
})
