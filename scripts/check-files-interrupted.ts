// Part of `pnpm check:files` (spec 125 US4, T031): the copies an earlier session left in the middle,
// as the window's transfer store holds them. The real store runs; only the commands are doubles.
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import * as vue from 'vue'
import { createPinia, defineStore, setActivePinia } from 'pinia'

import * as registry from '../src/lib/files/registry.ts'
import type { InterruptedCopy } from '../src/types/bindings/InterruptedCopy.ts'
import { runComposable } from './lib/composable-sandbox.ts'

/** The events these cases send; the generated `TransferEvent` cannot be imported outside the app. */
type TransferEvent =
  | { kind: 'waiting'; waiting: boolean }
  | { kind: 'done' }
  | { kind: 'cancelled' }
  | { kind: 'failed'; error: { code: string; message: string } }

const film: InterruptedCopy = {
  id: 'film',
  sourceId: 'peer:a',
  name: 'film.mp4',
  bytesDone: 5,
  bytesTotal: 10,
}
const photos: InterruptedCopy = { ...film, id: 'fotos', name: 'Fotos' }

function storeWith(overrides: Record<string, unknown> = {}) {
  const calls: string[] = []
  let hear: (event: TransferEvent) => void = () => assert.fail('not started')
  const files = {
    interruptedAsync: async () => {
      calls.push('list')
      return [film, photos]
    },
    interruptedContinueAsync: async (
      id: string,
      onEvent: (event: TransferEvent) => void,
    ) => {
      calls.push(`continue ${id}`)
      hear = onEvent
      return id
    },
    interruptedDiscardAsync: async (id: string) => {
      calls.push(`discard ${id}`)
    },
    transferCancelAsync: async (id: string) => {
      calls.push(`cancel ${id}`)
    },
    sourcesAsync: async () => ({
      devices: [{ id: 'peer:a', name: 'Laptop' }],
      contacts: [],
    }),
    ...overrides,
  }
  const modules: Record<string, unknown> = {
    vue,
    pinia: { defineStore },
    '~/lib/files/registry': registry,
    '~/composables/useFiles': { asFilesError: () => null },
  }
  setActivePinia(createPinia())
  const { useFilesTransfersStore } = runComposable(
    fileURLToPath(new URL('../src/stores/filesTransfers.ts', import.meta.url)),
    (name) => {
      assert.ok(Object.hasOwn(modules, name), `unexpected import: ${name}`)
      return modules[name]
    },
    { useFiles: () => files },
  )
  const store = useFilesTransfersStore()
  const listed = () => store.interrupted.map((copy: InterruptedCopy) => copy.id)
  return { store, calls, listed, tell: (e: TransferEvent) => hear(e) }
}

test('the interrupted copies are asked for once, and again after a failure', async () => {
  let fails = true
  const { store, listed } = storeWith({
    interruptedAsync: async () => {
      if (fails) throw new Error('no vault')
      return [film]
    },
  })
  await assert.rejects(store.loadInterruptedAsync())
  fails = false
  await store.loadInterruptedAsync()
  assert.deepEqual(listed(), ['film'])
  fails = true
  await store.loadInterruptedAsync()
})

test('a continued copy is a transfer of the tab and names the device it waits for', async () => {
  const { store, calls, listed, tell } = storeWith()
  await store.loadInterruptedAsync()
  await store.continueAsync(film, 'tab')
  assert.deepEqual(listed(), ['fotos'])
  const [transfer] = store.transfers
  assert.deepEqual(
    [transfer.id, transfer.op, transfer.tabId, transfer.state],
    ['film', 'copy', 'tab', 'running'],
  )
  tell({ kind: 'waiting', waiting: true })
  await vue.nextTick()
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(transfer.waitsFor, 'Laptop')
  assert.equal(store.continued, 0)
  tell({ kind: 'done' })
  assert.equal(store.continued, 1, 'the open folders load again')
  assert.equal(store.transfers.length, 0)
  assert.deepEqual(calls, ['list', 'continue film'])
})

test('a copy that cannot go on stays in the list', async () => {
  const { store, listed } = storeWith({
    interruptedContinueAsync: async () => {
      throw new Error('noSpace')
    },
  })
  await store.loadInterruptedAsync()
  await assert.rejects(store.continueAsync(film, 'tab'), /noSpace/)
  assert.deepEqual(listed(), ['film', 'fotos'])
  assert.equal(store.transfers.length, 0)
})

test('a discarded copy goes only once its data is gone', async () => {
  let fails = true
  const { store, listed } = storeWith({
    interruptedDiscardAsync: async () => {
      if (fails) throw new Error('noAccess')
    },
  })
  await store.loadInterruptedAsync()
  await assert.rejects(store.discardAsync(film))
  assert.deepEqual(listed(), ['film', 'fotos'])
  fails = false
  await store.discardAsync(film)
  assert.deepEqual(listed(), ['fotos'])
})

test('a copy is continued or discarded, not both', async () => {
  let gone = () => {}
  const { store, calls, listed } = storeWith({
    interruptedDiscardAsync: () =>
      new Promise<void>((resolve) => (gone = resolve)),
  })
  await store.loadInterruptedAsync()
  const discarded = store.discardAsync(film)
  assert.deepEqual(store.settling, ['film'], 'its buttons are off')
  await store.continueAsync(film, 'tab')
  assert.deepEqual(calls, ['list'], 'it was not continued')
  gone()
  await discarded
  assert.deepEqual([listed(), store.settling], [['fotos'], []])
})

test('a dismissed failure lists the copy again if its data could not go', async () => {
  const { store, calls, listed, tell } = storeWith()
  await store.loadInterruptedAsync()
  await store.continueAsync(film, 'tab')
  assert.deepEqual(listed(), ['fotos'])
  tell({ kind: 'failed', error: { code: 'noAccess', message: '' } })
  await store.cancelAsync(store.transfers[0].key)
  assert.deepEqual(calls, ['list', 'continue film', 'cancel film', 'list'])
  assert.deepEqual(listed(), ['film', 'fotos'], 'it can be discarded')
})

test('a cancelled copy is listed again once it has ended and its data could not go', async () => {
  const { store, calls, listed, tell } = storeWith()
  await store.loadInterruptedAsync()
  await store.continueAsync(film, 'tab')
  await store.cancelAsync(store.transfers[0].key)
  assert.deepEqual(calls, ['list', 'continue film', 'cancel film'])
  tell({ kind: 'cancelled' })
  await new Promise((resolve) => setImmediate(resolve))
  assert.deepEqual(calls.at(-1), 'list')
  assert.deepEqual(listed(), ['film', 'fotos'])
})

test('a list that was read before a copy was discarded does not bring it back', async () => {
  const answers: ((copies: InterruptedCopy[]) => void)[] = []
  const { store, listed, tell } = storeWith({
    interruptedAsync: () =>
      new Promise<InterruptedCopy[]>((resolve) => answers.push(resolve)),
  })
  const first = store.loadInterruptedAsync()
  answers[0]!([film, photos])
  await first
  await store.continueAsync(film, 'tab')
  tell({ kind: 'failed', error: { code: 'noAccess', message: '' } })
  const dismissed = store.cancelAsync(store.transfers[0].key)
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(answers.length, 2, 'asked before the other one is discarded')
  await store.discardAsync(photos)
  answers[1]!([film, photos])
  await dismissed
  assert.deepEqual(listed(), ['film'])
})
