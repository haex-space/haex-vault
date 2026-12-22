// Part of `pnpm check:settings`. Issue #1336 (UI-3, UI-7, UI-8), rule haex-vault-ui-feedback: the
// result of a server check is a toast, not a line under the setting; a store error that every open
// settings window watches is toasted once; a text setting applies when the field is left or on
// Enter, without an apply button.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

/** The Blossom server setting with `verdict` as the server's answer to the check. */
function blossom(verdict: string) {
  const shown: { kind: string; message: string }[] = []
  const setting = loadScriptSetup<{
    selected: { value: string }
    checkAsync: () => Promise<void>
  }>(
    'src/components/settings/chat/BlossomServerSetting.vue',
    ['selected', 'checkAsync'],
    {
      useErrorString: () => ({ errString: String }),
      useFieldLabels: () => ({}),
      imports: {
        '@tauri-apps/api/core': {
          invoke: async () => ({ verdict, reason: null, status: null }),
        },
        'vue-sonner': {
          toast: {
            error: (message: string) => shown.push({ kind: 'error', message }),
            success: (message: string) =>
              shown.push({ kind: 'success', message }),
          },
        },
      },
      autoImports: {
        usePreferences: () => ({}),
        onVaultTablesChanged: () => {},
      },
    },
  )
  setting.selected.value = 'https://blossom.example'
  return { setting, shown }
}

test('a Blossom server that takes files is a success toast', async () => {
  const { setting, shown } = blossom('accepts')
  await setting.checkAsync()
  assert.deepEqual(shown, [
    { kind: 'success', message: 'settings.chat.server.verdict.accepts' },
  ])
})

test('a Blossom server that refuses files is an error toast, no line under the setting', async () => {
  const { setting, shown } = blossom('refuses')
  await setting.checkAsync()
  assert.deepEqual(shown, [
    { kind: 'error', message: 'settings.chat.server.verdict.refuses' },
  ])
  assert.doesNotMatch(
    readFileSync(
      'src/components/settings/chat/BlossomServerSetting.vue',
      'utf8',
    ),
    /settings-chat-server-result/,
  )
})

test('a failed load of the devices is toasted once for every open settings window', () => {
  const view = readFileSync(
    'src/components/settings/FederationView.vue',
    'utf8',
  )
  assert.match(
    view,
    /toast\.error\(`\$\{t\('settings\.federation\.loadFailed'\)\}: \$\{error\}`, \{\s*id: '[a-z-]+',?\s*\}\)/,
  )
})

test('the effort levels of a model apply when the field is left or on Enter, without a button', () => {
  const controls = readFileSync(
    'src/components/settings/provider/ModelCapabilityControls.vue',
    'utf8',
  )
  assert.doesNotMatch(controls, /saveLevels/)
  assert.match(controls, /@blur="commitLevelsAsync"/)
  assert.match(controls, /@keydown\.enter="onEnter"/)
})
