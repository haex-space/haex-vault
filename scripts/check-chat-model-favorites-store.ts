// Race and persistence behavior of the model picker's vault favorites (spec 120 FR-015 to FR-019).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { createFavoritesStore } from '../src/lib/models/favoritesStore.ts'

// The favorites state machine (FR-015 to FR-019).
function storeWith(options: {
  stored?: string[]
  failRead?: boolean
  failWrite?: boolean
  failFirstWrite?: boolean
}) {
  const writes: string[][] = []
  const changes: string[][] = []
  const errors: number[] = []
  const gates: Array<() => void> = []
  let writeCount = 0
  const store = createFavoritesStore({
    read: async () => {
      if (options.failRead) throw new Error('read')
      return options.stored ?? []
    },
    write: async (list) => {
      writeCount++
      await new Promise<void>((resolve) => gates.push(resolve))
      if (options.failWrite || (options.failFirstWrite && writeCount === 1)) {
        throw new Error('write')
      }
      writes.push([...list])
    },
    onChange: (list) => changes.push([...list]),
    onError: () => errors.push(1),
  })
  const release = async () => {
    // Let the queued write start, then let it finish.
    await new Promise((resolve) => setTimeout(resolve, 0))
    gates.shift()?.()
  }
  return { store, writes, changes, errors, release }
}

test('a toggle before a successful load is refused and writes nothing', async () => {
  const { store, writes, errors } = storeWith({ stored: ['a'] })
  assert.equal(store.loaded, false)
  assert.equal(await store.toggle('b'), false)
  assert.deepEqual(writes, [])
  assert.deepEqual(store.list, [])
  assert.equal(errors.length, 0)
})

test('after a failed load a toggle is refused and the failure was reported once', async () => {
  const { store, writes, errors } = storeWith({ failRead: true })
  await store.load()
  assert.equal(store.loaded, false)
  assert.equal(await store.toggle('b'), false)
  assert.deepEqual(writes, [])
  assert.equal(errors.length, 1)
})

test('after a successful load a toggle appends or removes and writes the whole list', async () => {
  const { store, writes, release } = storeWith({ stored: ['a'] })
  await store.load()
  assert.equal(store.loaded, true)
  const added = store.toggle('b')
  assert.deepEqual(store.list, ['a', 'b'])
  await release()
  assert.equal(await added, true)
  const removed = store.toggle('a')
  assert.deepEqual(store.list, ['b'])
  await release()
  await removed
  assert.deepEqual(writes, [['a', 'b'], ['b']])
})

test('a failed write restores the list as it was and reports once', async () => {
  const { store, changes, errors, release } = storeWith({
    stored: ['a'],
    failWrite: true,
  })
  await store.load()
  const result = store.toggle('b')
  assert.deepEqual(store.list, ['a', 'b'])
  await release()
  assert.equal(await result, false)
  assert.deepEqual(store.list, ['a'])
  assert.deepEqual(changes.at(-1), ['a'])
  assert.equal(errors.length, 1)
})

test('writes happen in call order', async () => {
  const { store, writes, release } = storeWith({ stored: [] })
  await store.load()
  const first = store.toggle('a')
  const second = store.toggle('b')
  await release()
  await release()
  await Promise.all([first, second])
  assert.deepEqual(writes, [['a'], ['a', 'b']])
  assert.deepEqual(store.list, ['a', 'b'])
})

test('a later queued toggle rebases after an earlier write fails', async () => {
  const { store, writes, release } = storeWith({ failFirstWrite: true })
  await store.load()
  const first = store.toggle('a')
  const second = store.toggle('b')
  assert.deepEqual(store.list, ['a', 'b'])
  await release()
  assert.equal(await first, false)
  await release()
  assert.equal(await second, true)
  assert.deepEqual(writes, [['b']])
  assert.deepEqual(store.list, ['b'])
})

test('a read that overlaps a pending toggle cannot replace the stored list', async () => {
  let finishRead!: (value: string[]) => void
  let finishWrite!: () => void
  let readCount = 0
  const store = createFavoritesStore({
    read: () => {
      readCount++
      if (readCount === 1) return Promise.resolve([])
      return new Promise((resolve) => (finishRead = resolve))
    },
    write: async () => new Promise<void>((resolve) => (finishWrite = resolve)),
    onChange: () => {},
    onError: () => {},
  })
  await store.load()
  const toggle = store.toggle('new')
  const load = store.load()
  finishRead([])
  await load
  finishWrite()
  assert.equal(await toggle, true)
  assert.equal(store.loaded, true)
  assert.deepEqual(store.list, ['new'])
  const next = store.toggle('later')
  await new Promise((resolve) => setTimeout(resolve, 0))
  finishWrite()
  assert.equal(await next, true)
  assert.deepEqual(store.list, ['new', 'later'])
})

test('a second load replaces the list', async () => {
  let stored = ['a']
  const store = createFavoritesStore({
    read: async () => stored,
    write: async () => {},
    onChange: () => {},
    onError: () => {},
  })
  await store.load()
  assert.deepEqual(store.list, ['a'])
  stored = ['b', 'c']
  await store.load()
  assert.deepEqual(store.list, ['b', 'c'])
})
