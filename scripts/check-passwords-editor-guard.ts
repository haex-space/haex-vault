// Part of `pnpm check:passwords`: closing the tab while the entry editor's draft is stashed (the
// detour to the generator) still asks (spec 034).
import assert from 'node:assert/strict'
import { test } from 'node:test'
import type * as vue from 'vue'

import * as draft from '../src/lib/passwords/draft.ts'
import { createDraftStash } from '../src/lib/passwords/draftStash.ts'
import { useUnsavedLeave } from '../src/composables/useUnsavedLeave.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

async function leaveEditorAsync(edit: boolean) {
  const stash = createDraftStash<unknown>()
  let guard: (() => unknown) | null = null
  const editor = loadScriptSetup<{ draft: vue.Ref<{ title: string }> }>(
    'src/components/passwords/EntryEditor.vue',
    ['draft'],
    {
      props: { itemId: null },
      useTabRouter: () => ({ route: { path: '/entry/new', query: {} } }),
      useErrorString: () => ({ errString: String }),
      usePasswordsStore: () => ({}),
      imports: {
        'vue-sonner': { toast: { error: () => {} } },
        '~/lib/passwords/draft': draft,
        '~/lib/passwords/format': { displayTitle: () => null },
        '~/lib/passwords/registry': {
          entryTab: () => 'details',
          withEntryTab: () => '',
        },
      },
      autoImports: {
        useUnsavedLeave,
        usePasswordsDraftsStore: () => stash,
        usePasswords: () => ({}),
        useWmTab: () => ({
          tabId: 'tab',
          registerCloseGuard: (next: () => unknown) => {
            guard = next
            return () => {
              guard = null
            }
          },
          registerNavigationGuard: () => () => {},
        }),
      },
    },
  )
  await editor.mount()
  if (edit) editor.draft.value.title = 'typed'
  await editor.unmount()
  return (guard as (() => unknown) | null)?.() ?? null
}

test('a stashed draft keeps the close guard, an untouched editor leaves none', async () => {
  assert.ok(await leaveEditorAsync(true))
  assert.equal(await leaveEditorAsync(false), null)
})
