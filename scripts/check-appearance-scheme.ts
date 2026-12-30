// Run with `node --test scripts/check-appearance*.ts`. Spec 127 (research R7): a color scheme chosen
// on the first start is stored by the vault that has none, and a vault's own scheme wins.
import assert from 'node:assert/strict'
import { dirname, resolve } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import * as vue from 'vue'
import * as colorScheme from '../src/lib/settings/colorScheme.ts'
import { runComposable } from './lib/composable-sandbox.ts'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/** A fresh composable over a vault that holds `stored`; `writes` lists what it stores. */
function load(stored: string | null) {
  const writes: unknown[] = []
  const classes = new Set<string>()
  const mod = runComposable(
    resolve(root, 'src/composables/useColorScheme.ts'),
    (specifier) => {
      if (specifier === 'vue') return vue
      if (specifier === '~/lib/settings/colorScheme') return colorScheme
      if (specifier === '~/composables/usePreferences')
        return {
          usePreferences: () => ({
            getPrefAsync: async () => stored,
            setPrefAsync: async (
              _scope: unknown,
              _key: string,
              value: string,
            ) => void writes.push(value),
          }),
        }
      throw new Error(`unexpected import '${specifier}'`)
    },
    {
      window: {
        matchMedia: () => ({ matches: false, addEventListener: () => {} }),
      },
      document: {
        documentElement: {
          classList: {
            toggle: (name: string, on: boolean) =>
              on ? classes.add(name) : classes.delete(name),
          },
          style: {},
        },
      },
    },
  ) as {
    useColorScheme: () => {
      show: (next: 'light' | 'dark' | 'system') => void
      loadAsync: () => Promise<void>
      scheme: { value: string }
    }
  }
  return { ...mod.useColorScheme(), writes, classes }
}

test('a vault without a scheme stores the chosen one, the preset included', async () => {
  for (const chosen of ['dark', 'system'] as const) {
    const scheme = load(null)
    scheme.show(chosen)
    await scheme.loadAsync()
    assert.deepEqual(scheme.writes, [chosen])
    assert.equal(scheme.scheme.value, chosen)
  }
})

test("a vault's own scheme wins over the chosen one", async () => {
  const scheme = load('light')
  scheme.show('dark')
  assert.ok(scheme.classes.has('dark'), 'the choice shows at once')
  await scheme.loadAsync()
  assert.deepEqual(scheme.writes, [])
  assert.equal(scheme.scheme.value, 'light')
  assert.ok(!scheme.classes.has('dark'))
})

test('without a choice an opened vault stores nothing', async () => {
  const scheme = load(null)
  await scheme.loadAsync()
  assert.deepEqual(scheme.writes, [])
})
