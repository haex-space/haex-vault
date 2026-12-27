// Part of `pnpm check:chat-state` (spec 072 US2): a contact conversation longer than one page of
// `chat_peer_messages_list` shows its older messages page by page, and a refresh keeps them.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { effectScope, ref } from 'vue'
import * as vue from 'vue'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'
import { flush } from './lib/chat-state-harness.ts'

interface Row {
  id: string
  own: boolean
  sortAt: number
}

const order = (a: Row, b: Row) =>
  a.sortAt - b.sortAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)

function open(total: number, sortAt = (i: number) => i + 1) {
  const rows: Row[] = Array.from({ length: total }, (_, i) => ({
    id: `m${String(i).padStart(3, '0')}`,
    own: true,
    sortAt: sortAt(i),
  }))
  let changed: () => Promise<void> = async () => {}
  const commands = {
    messagesAsync: async (_id: string, before?: Row) =>
      rows
        .filter((r) => !before || order(r, before) < 0)
        .sort(order)
        .slice(-200),
    protectionAsync: async () => null,
    viewingAsync: async () => {},
    readAsync: async () => {},
  }
  const modules: Record<string, unknown> = {
    vue,
    '@tauri-apps/api/event': { listen: async () => () => {} },
    '~/composables/useConversations': {
      useConversationCommands: () => commands,
    },
    '~/composables/useWmTab': { useWmTab: () => ({}) },
    '~/stores/windowManager': {
      useWindowManagerStore: () => ({ windows: [] }),
    },
  }
  const { usePeerConversation } = runComposable(
    composablePath('usePeerConversation'),
    (specifier) => modules[specifier],
    {
      onVaultTablesChanged: (_t: string[], handler: () => Promise<void>) => {
        changed = handler
      },
    },
  )
  const peer = effectScope().run(() => usePeerConversation(ref('t'), String))
  const ids = () => peer.messages.value.map((m: Row) => m.id)
  return { peer, rows, ids, changed: () => changed() }
}

test('older messages load page by page up to the first one', async () => {
  const { peer, ids } = open(450)
  await flush()
  assert.equal(ids().length, 200)

  await peer.loadOlder()
  assert.equal(ids().length, 400)
  await peer.loadOlder()
  assert.equal(ids().length, 450)
  assert.equal(ids()[0], 'm000')
  assert.equal(new Set(ids()).size, 450)
})

test('a refresh keeps the older pages while new messages arrive', async () => {
  const { peer, rows, ids, changed } = open(450)
  await flush()
  await peer.loadOlder()
  const oldest = ids()[0]
  rows.push({ id: 'new', own: true, sortAt: 1000 })

  await changed()

  assert.ok(ids().includes('new'))
  assert.ok(ids().includes(oldest))
})

test('paging goes on through a full page of the same millisecond', async () => {
  const { peer, ids } = open(450, () => 7)
  await flush()
  await peer.loadOlder()
  await peer.loadOlder()
  assert.equal(new Set(ids()).size, 450)
})

test('a refresh keeps the oldest shown message when its millisecond is cut', async () => {
  const { rows, ids, changed } = open(201, (i) => (i < 3 ? 1 : i))
  await flush()
  assert.equal(ids()[0], 'm001')
  rows.push({ id: 'new', own: true, sortAt: 1000 })

  await changed()

  assert.ok(ids().includes('m001'))
})
