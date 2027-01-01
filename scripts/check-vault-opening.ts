// Spec 127: what the start page and the onboarding share when they go into a vault
// (`useVaultOpening`). Run with `pnpm check:vault-lifecycle`.
import assert from 'node:assert/strict'
import { ref } from 'vue'
import { test } from 'node:test'
import { composablePath, runComposable } from './lib/chat-state-harness.ts'

// Spec 127: the onboarding holds still from the moment a vault is there until its workspace opens.
test('useVaultOpening says it is opening until the workspace is there', async () => {
  let loaded = () => {}
  let arrived = () => {}
  const opened = runComposable(
    composablePath('useVaultOpening'),
    () => ({ toast: { error: () => {} } }),
    {
      ref,
      useInstancesStore: () => ({ setActiveInstance() {} }),
      useLanguage: () => ({
        loadAsync: () => new Promise<void>((resolve) => (loaded = resolve)),
      }),
      usePickedFile: () => ({}),
      useErrorString: () => ({ errString: String }),
      navigateTo: () => new Promise<void>((resolve) => (arrived = resolve)),
    },
  ) as {
    useVaultOpening: () => {
      opening: { value: boolean }
      openedAsync: (name: string) => Promise<void>
    }
  }
  const { opening, openedAsync } = opened.useVaultOpening()

  const done = openedAsync('vault-a')
  assert.equal(opening.value, true)
  loaded()
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(opening.value, true)
  arrived()
  await done
  assert.equal(opening.value, false)
})

test('useVaultOpening holds while the file dialog is open and says when the workspace does not open', async () => {
  let picked = (_file: null) => {}
  const toasts: string[] = []
  const opened = runComposable(
    composablePath('useVaultOpening'),
    () => ({ toast: { error: (m: string) => toasts.push(m) } }),
    {
      ref,
      useI18n: () => ({ t: (key: string) => key }),
      useInstancesStore: () => ({ setActiveInstance() {} }),
      useLanguage: () => ({ loadAsync: async () => {} }),
      usePickedFile: () => ({
        pickOneAsync: () => new Promise<null>((resolve) => (picked = resolve)),
      }),
      useErrorString: () => ({ errString: String }),
      navigateTo: async () => {
        throw new Error('no such chunk')
      },
    },
  ) as {
    useVaultOpening: () => {
      choosing: { value: boolean }
      opening: { value: boolean }
      chooseVaultFileAsync: () => Promise<void>
      openedAsync: (name: string) => Promise<void>
    }
  }
  const vault = opened.useVaultOpening()

  const chosen = vault.chooseVaultFileAsync()
  assert.equal(vault.choosing.value, true)
  picked(null)
  await chosen
  assert.equal(vault.choosing.value, false)

  await vault.openedAsync('vault-a')
  assert.deepEqual(toasts, ['Error: no such chunk'])
  assert.equal(vault.opening.value, false)
})
