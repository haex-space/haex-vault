// Part of `pnpm check:contacts`: the contact editor asks before unsaved input is lost by moving
// the tab or closing it (spec 051 FR-007b).
import assert from 'node:assert/strict'
import { test } from 'node:test'
import type * as vue from 'vue'

import { useUnsavedLeave } from '../src/composables/useUnsavedLeave.ts'
import * as draft from '../src/lib/contacts/draft.ts'
import * as kinds from '../src/lib/contacts/kinds.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

type Move = {
  to: { path: string; query: Record<string, string> }
  proceed: () => void
}

async function openEditorAsync() {
  let close: (() => unknown) | null = null
  let move: ((next: Move) => boolean) | null = null
  const editor = loadScriptSetup<{
    draft: vue.Ref<draft.Draft>
    askingToLeave: vue.Ref<boolean>
    discard: () => void
  }>(
    'src/components/contacts/EntryEditor.vue',
    ['draft', 'askingToLeave', 'discard'],
    {
      useTabRouter: () => ({
        route: { path: '/entry/new/edit', params: { id: 'new' }, query: {} },
        replace: () => {},
      }),
      useErrorString: () => ({ errString: String }),
      useFieldLabels: () => ({}),
      imports: {
        'vue-sonner': { toast: { error: () => {} } },
        '~/lib/contacts/draft': draft,
        '~/lib/contacts/kinds': kinds,
        '~/lib/contacts/menuFocus': { focusAfterMenu: () => 'keep' },
        '~/lib/contacts/registry': { NEW_CONTACT: 'new' },
        '~/lib/contacts/self': { SELF_CONTACT_ID: 'self' },
      },
      autoImports: {
        useUnsavedLeave,
        useContactsStore: () => ({}),
        useContacts: () => ({}),
        useContactLabels: () => ({ kindName: String }),
        useTemplateRef: () => ({ value: null }),
        useWmTab: () => ({
          registerCloseGuard: (next: () => unknown) => {
            close = next
            return () => {
              close = null
            }
          },
          registerNavigationGuard: (next: (move: Move) => boolean) => {
            move = next
            return () => {
              move = null
            }
          },
        }),
      },
    },
  )
  await editor.mount()
  return {
    editor,
    asksOnClose: () => Boolean((close as (() => unknown) | null)?.()),
    moveTo: (path: string, proceed: () => void = () => {}) =>
      (move as ((next: Move) => boolean) | null)?.({
        to: { path, query: {} },
        proceed,
      }) ?? false,
  }
}

test('an untouched editor asks nothing', async () => {
  const { asksOnClose, moveTo } = await openEditorAsync()
  assert.equal(asksOnClose(), false)
  assert.equal(moveTo('/'), false)
})

test('typed input holds the move back until it is discarded', async () => {
  const { editor, asksOnClose, moveTo } = await openEditorAsync()
  editor.draft.value.head.givenName = 'Ada'
  assert.equal(asksOnClose(), true)
  assert.equal(moveTo('/entry/new/edit'), false)
  let moved = false
  assert.equal(
    moveTo('/entry/other', () => {
      moved = true
    }),
    true,
  )
  assert.equal(editor.askingToLeave.value, true)
  editor.discard()
  assert.equal(moved, true)
  assert.equal(asksOnClose(), false)
  await editor.unmount()
})
