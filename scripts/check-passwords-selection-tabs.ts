// Part of `pnpm check:passwords` (spec 034 FR-012): the selection of the entry list is local to the
// window. The passwords app runs in several windows at once, so each tab has its own selection, and
// no component reaches past its tab to the store's selections.
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { test } from 'node:test'
import * as pinia from 'pinia'
import * as vue from 'vue'

import * as selection from '../src/lib/passwords/selection.ts'
import { runComposable } from './lib/composable-sandbox.ts'

const root = resolve(import.meta.dirname, '..')

function loadStore(tab: { tabId: string }) {
  const imports: Record<string, unknown> = {
    vue,
    pinia,
    '~/lib/passwords/selection': selection,
    '~/composables/useWmTab': { useWmTab: () => tab },
  }
  pinia.setActivePinia(pinia.createPinia())
  return runComposable(
    resolve(root, 'src/stores/passwordsSelection.ts'),
    (name: string) => {
      assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
      return imports[name]
    },
  )
}

test('two tabs of the passwords app select independently', () => {
  const tab = { tabId: 'a' }
  const { usePasswordsSelection } = loadStore(tab)
  const a = usePasswordsSelection()
  tab.tabId = 'b'
  const b = usePasswordsSelection()

  a.selectEvery(['e1', 'e2'])
  assert.deepEqual([...a.ids], ['e1', 'e2'])
  assert.equal(b.active, false)
  assert.equal(b.isIdSelected('e1'), false)

  b.toggleId('e3')
  assert.deepEqual([...b.ids], ['e3'])
  assert.deepEqual([...a.ids], ['e1', 'e2'])

  a.clear()
  assert.equal(a.count, 0)
  assert.deepEqual([...b.ids], ['e3'])
})

test('components use the selection of their own tab', () => {
  const dirs = ['src/components/passwords', 'src/composables']
  for (const dir of dirs) {
    for (const name of readdirSync(resolve(root, dir))) {
      const source = readFileSync(resolve(root, join(dir, name)), 'utf8')
      assert.doesNotMatch(
        source,
        /usePasswordsSelectionStore\(\)/,
        `${dir}/${name} uses the selection of every tab`,
      )
    }
  }
})
