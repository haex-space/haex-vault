// Part of `pnpm check:chat-state` (spec 125 US1, US2): where a file above the chat limit goes from the
// attach button, and what a conversation reloads for its share cards. Runs the real composables with
// the system's dialog and the backend replaced.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import * as vue from 'vue'

import { composablePath, runComposable } from './lib/composable-sandbox.ts'

const LIMIT = 100
type Toast = { text: string; action?: { onClick: () => void } }

/** The attachments of a conversation in which `picked` (path → size) was chosen. */
function attachments(
  picked: Record<string, number>,
  { direct = true, hasServer = true, reading = (_path: string) => {} } = {},
) {
  const toasts: Toast[] = []
  let filesOpened = 0
  const threadId = vue.ref<string | null>('a')
  const imports: Record<string, unknown> = {
    'vue-sonner': {
      toast: {
        error: (text: string, options?: Omit<Toast, 'text'>) =>
          toasts.push({ text, ...options }),
      },
    },
  }
  const { usePeerAttachments } = runComposable(
    composablePath('usePeerAttachments'),
    (name) => {
      assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
      return imports[name]
    },
    {
      ref: vue.ref,
      useErrorString: () => ({ errString: String }),
      usePickedFile: () => ({
        pickManyAsync: async () => Object.keys(picked),
        nameOfAsync: async (path: string) => path.slice(1),
      }),
      useConversationCommands: () => ({
        sizeAsync: async (path: string) => {
          reading(path)
          if (Number.isNaN(picked[path])) throw new Error(`unreadable ${path}`)
          return { size: picked[path], limit: LIMIT }
        },
      }),
    },
  )
  const state = usePeerAttachments({
    threadId,
    sending: vue.ref(false),
    canAttach: vue.ref(true),
    hasServer: vue.ref(hasServer),
    direct: vue.ref(direct),
    openFiles: () => (filesOpened += 1),
  })
  const names = (list: vue.Ref<{ name: string }[]>) =>
    list.value.map((file) => file.name)
  return {
    ...state,
    threadId,
    toasts,
    filesOpened: () => filesOpened,
    attached: () => names(state.files),
    offered: () => names(state.large),
  }
}

test('files above the limit go to one dialog, the others stay beside the message', async () => {
  const state = attachments({ '/film': 500, '/foto': 10, '/film2': 101 })
  await state.attach()
  assert.deepEqual(state.offered(), ['film', 'film2'])
  assert.deepEqual(state.attached(), ['foto'])
  assert.deepEqual(state.toasts, [])
})

test('a file that cannot be read keeps none of the others back', async () => {
  const state = attachments({ '/film': 500, '/kaputt': NaN, '/foto': 10 })
  await state.attach()
  assert.deepEqual(state.offered(), ['film'])
  assert.deepEqual(state.attached(), ['foto'])
  assert.deepEqual(
    state.toasts.map((toast) => toast.text),
    ['Error: unreadable /kaputt'],
  )
})

test('a file that cannot be read in a conversation left meanwhile shows no toast', async () => {
  const read: string[] = []
  const state = attachments(
    { '/kaputt': NaN, '/foto': 10 },
    {
      reading: (path) => {
        read.push(path)
        state.threadId.value = 'b'
      },
    },
  )
  await state.attach()
  assert.deepEqual(read, ['/kaputt'], 'left while the first file was read')
  assert.deepEqual(state.toasts, [])
})

test('without a Blossom-Server every file for a contact is shared', async () => {
  const state = attachments({ '/film': 500, '/foto': 10 }, { hasServer: false })
  await state.attach()
  assert.deepEqual(state.offered(), ['film', 'foto'])
  assert.deepEqual(state.attached(), [], 'nothing waits for an upload')
  assert.deepEqual(state.toasts, [])
})

test('in a group a file above the limit still leads to the file browser', async () => {
  const state = attachments({ '/film': 500 }, { direct: false })
  await state.attach()
  assert.deepEqual(state.offered(), [])
  assert.equal(state.toasts[0]?.text, 'chat.file.tooLarge')
  state.toasts[0]?.action?.onClick()
  assert.equal(state.filesOpened(), 1)
})

test('a file that is only too much together with the others can be shared, too', async () => {
  const state = attachments({ '/a': 60, '/b': 60 })
  await state.attach()
  assert.deepEqual(state.attached(), ['a'])
  assert.deepEqual(state.offered(), [], 'the way out is offered, not taken')
  assert.equal(state.toasts[0]?.text, 'chat.file.tooLargeTogether')
  state.toasts[0]?.action?.onClick()
  assert.deepEqual(state.offered(), ['b'])
  assert.equal(state.filesOpened(), 0)
})

test('nothing is offered to the next conversation', async () => {
  const state = attachments({ '/a': 60, '/b': 60, '/film': 500 })
  await state.attach()
  state.threadId.value = 'b'
  state.reset()
  assert.deepEqual(state.offered(), [])
  state.toasts[0]?.action?.onClick()
  assert.deepEqual(state.offered(), [], 'the toast of the last conversation')
})

test('an access that changed in "Meine Dateifreigaben" shows on the card', async () => {
  let active = true
  const listeners: { tables: string[]; run: () => Promise<void> }[] = []
  const imports: Record<string, unknown> = {
    '@tauri-apps/api/event': { listen: async () => () => {} },
    vue: { ...vue, onScopeDispose: () => {} },
    '~/composables/useConversations': {
      useConversationCommands: () => ({
        viewingAsync: async () => {},
        readAsync: async () => {},
        protectionAsync: async () => null,
        messagesAsync: async () => [
          { id: 'm', own: true, sortAt: 1, shares: [{ id: 's', active }] },
        ],
      }),
    },
    '~/composables/useWmTab': { useWmTab: () => ({}) },
    '~/stores/windowManager': {
      useWindowManagerStore: () => ({ windows: [] }),
    },
  }
  const { usePeerConversation } = runComposable(
    composablePath('usePeerConversation'),
    (name) => {
      assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
      return imports[name]
    },
    {
      onVaultTablesChanged: (tables: string[], run: () => Promise<void>) =>
        listeners.push({ tables, run }),
    },
  )
  const { messages, refresh } = usePeerConversation(vue.ref('a'), String)
  await refresh()
  assert.equal(messages.value[0].shares[0].active, true)

  active = false
  const listener = listeners.find(({ tables }) =>
    tables.includes('haex_file_share_grants'),
  )
  assert.ok(listener, 'the conversation follows the access rights')
  await listener.run()
  assert.equal(messages.value[0].shares[0].active, false)
})

/** The share cards of a conversation; the backend's `answers` come when the test gives them. */
function shareCards() {
  const answers: ((found: unknown) => void)[] = []
  const scope = vue.effectScope()
  const imports: Record<string, unknown> = {
    '@tauri-apps/api/core': {
      invoke: () => new Promise((resolve) => answers.push(resolve)),
    },
    'vue-sonner': { toast: { error: assert.fail } },
    '~/composables/useFiles': { asFilesError: () => null },
  }
  const { usePeerShares } = runComposable(
    composablePath('usePeerShares'),
    (name) => {
      assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
      return imports[name]
    },
    {
      ref: vue.ref,
      onScopeDispose: vue.onScopeDispose,
      useErrorString: () => ({ errString: String }),
      useAction: () => assert.fail,
      useActionOrThrow: () => assert.fail,
      useFilesTransfersStore: () => ({}),
    },
  )
  const shares = scope.run(() =>
    usePeerShares(vue.ref({ displayName: 'Ben' }), 'tab'),
  )
  return { shares, answers, leave: () => scope.stop() }
}
const card = { id: 's', name: 'film', size: 1 }

test('an answer to an earlier question for the same card changes nothing', async () => {
  const { shares, answers } = shareCards()
  const found = { state: 'ready', storageId: 'share:x', path: '/film' }

  const copied = shares.copy(card)
  shares.reset()
  const opened = shares.open(card)
  answers[0]?.(found)
  await copied
  assert.equal(shares.copying.value, null, 'the conversation was left')
  assert.equal(shares.asking.value, 's', 'the later question still runs')
  answers[1]?.(found)
  await opened
  assert.equal(shares.viewing.value?.path, '/film')
  assert.equal(shares.asking.value, null)
})

test('an answer after the conversation is gone shows no toast', async () => {
  const { shares, answers, leave } = shareCards()
  const opened = shares.open(card)
  leave()
  answers[0]?.({ state: 'unreachable' })
  await opened
  assert.equal(shares.viewing.value, null)
})

test('a size counted only up to the limit is marked as larger', async () => {
  const state = attachments({ '/stream': LIMIT + 1, '/film': 500 })
  await state.attach()
  assert.deepEqual(
    state.large.value.map((file: { atLeast?: boolean }) => file.atLeast),
    [true, false],
  )
})
