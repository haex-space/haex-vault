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

type Guard = {
  choices?: { id: string; select: () => void }[]
  confirmAsync: () => Promise<void> | Promise<boolean>
}

async function openEditorAsync(contacts: Record<string, unknown> = {}) {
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
        useContactsStore: () => ({ quietReloadAsync: async () => {} }),
        useContacts: () => contacts,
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
    /** Answers the close confirmation with `id`, as `CloseConfirm` and the close do. */
    closeWith: (id: string) => {
      const guard = (close as (() => unknown) | null)?.() as Guard
      guard.choices?.find((choice) => choice.id === id)?.select()
      return guard.confirmAsync()
    },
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

test('a label chosen for a still empty value counts as input', async () => {
  const { editor, asksOnClose } = await openEditorAsync()
  editor.draft.value.values[0]!.label = 'custom:Emergency line'
  assert.equal(asksOnClose(), true)
  await editor.unmount()
})

test('closing offers to save and stays open when the save fails', async () => {
  let writes = 0
  let fail = true
  const { editor, closeWith } = await openEditorAsync({
    createAsync: async () => {
      writes += 1
      if (fail) throw new Error('refused')
      return { id: 'saved' }
    },
  })
  editor.draft.value.head.givenName = 'Ada'
  assert.equal(await closeWith('discard'), true)
  assert.equal(await closeWith('another'), false)
  assert.equal(writes, 0)
  assert.equal(await closeWith('save'), false)
  fail = false
  const both = await Promise.all([closeWith('save'), closeWith('save')])
  assert.deepEqual(both, [true, true])
  assert.equal(writes, 2)
  await editor.unmount()
})
