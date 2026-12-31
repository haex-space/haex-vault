// Part of `pnpm check:wiki` (spec 133, US3): what the store holds when a part of it cannot be read.
// The real store runs; only the commands are doubles.
import assert from 'node:assert/strict'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import * as vue from 'vue'
import { createPinia, defineStore, setActivePinia } from 'pinia'

import { runComposable } from './lib/composable-sandbox.ts'

const wikis = [
  { id: 'w', name: 'Physik', pages: [{ id: 'p', title: 'Pendel' }] },
]
const labels = { tags: [{ tag: 'physik', pages: 1 }], properties: [] }

function storeWith(commands: Record<string, () => unknown>) {
  const modules: Record<string, unknown> = {
    vue,
    pinia: { defineStore },
    '@tauri-apps/api/core': {
      invoke: async (command: string) => commands[command]!(),
    },
  }
  setActivePinia(createPinia())
  const { useWikiStore } = runComposable(
    fileURLToPath(new URL('../src/stores/wiki.ts', import.meta.url)),
    (name) => {
      assert.ok(Object.hasOwn(modules, name), `unexpected import: ${name}`)
      return modules[name]
    },
    {
      useErrorString: () => ({
        errString: (error: Error) => error.message,
      }),
      useI18n: () => ({ locale: vue.ref('de') }),
      onVaultTablesChanged: () => {},
    },
  )
  return useWikiStore()
}

const fail = (message: string) => () => {
  throw new Error(message)
}

test('the pages are there when only the labels cannot be read, and a second try brings these', async () => {
  const commands: Record<string, () => unknown> = {
    brain_wiki_contents: () => wikis,
    brain_wiki_labels: fail('no labels'),
  }
  const store = storeWith(commands)
  await store.reloadAsync()
  assert.equal(store.loaded, true)
  assert.deepEqual(store.wikis, wikis)
  assert.equal(store.lastError, 'no labels')
  commands.brain_wiki_labels = () => labels
  const again = store.reloadAsync()
  assert.equal(store.failed, true, 'the way to try again stays meanwhile')
  await again
  assert.deepEqual(store.labels, labels)
  assert.equal(store.lastError, null)
  assert.equal(store.failed, false)
  commands.brain_wiki_labels = fail('no labels')
  await store.reloadAsync()
  assert.deepEqual(store.labels.tags, [], 'no older labels beside newer pages')
})

test('nothing counts as loaded when the wikis cannot be read', async () => {
  const store = storeWith({
    brain_wiki_contents: fail('no wikis'),
    brain_wiki_labels: () => labels,
  })
  await store.reloadAsync()
  assert.equal(store.loaded, false)
  assert.equal(store.lastError, 'no wikis')
})
