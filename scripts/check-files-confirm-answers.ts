// Run with `pnpm check:files`. Issue #1336 (UI-2), rule
// haex-vault-ui-feedback: a confirmation closes as soon as it is answered, so an answer that does
// not reach the backend shows as a toast; otherwise the person believes it answered while the
// backend waits until its timeout. The same holds for dismissing the copy notice.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { reactive, watch } from 'vue'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

/** The doubles every case shares: an `invoke` that fails, and the toasts shown. */
function failing() {
  const toasts: string[] = []
  return {
    toasts,
    imports: {
      '@tauri-apps/api/core': {
        invoke: async () => {
          throw new Error('backend gone')
        },
      },
      '@tauri-apps/api/event': { listen: async () => () => {} },
      'vue-sonner': {
        toast: { error: (message: string) => toasts.push(message) },
      },
    },
    useErrorString: () => ({ errString: (e: unknown) => String(e) }),
  }
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0))

/** Loads a queue-based confirmation, puts one request in line and answers it with `answer`. */
async function answerFails(
  file: string,
  answer: (bindings: Record<string, unknown>) => unknown,
  extra: { bindings?: string[]; imports?: Record<string, unknown> } & Record<
    string,
    unknown
  > = {},
) {
  const { toasts, imports, ...globals } = failing()
  const { bindings = ['answerAsync'], imports: more, ...autoImports } = extra
  const dialog = loadScriptSetup<Record<string, unknown>>(
    file,
    ['queue', ...bindings],
    {
      ...globals,
      imports: { ...imports, ...more },
      autoImports: { reactive, ...autoImports },
    },
  )
  ;(dialog.queue as { value: unknown[] }).value = [
    {
      requestId: 'r1',
      agentId: 'builtin',
      kind: 'storage',
      folders: [],
      options: [],
    },
  ]
  await answer(dialog)
  await flush()
  return toasts
}

test('a failed answer to a contact share confirmation is a toast', async () => {
  const toasts = await answerFails(
    'src/components/contacts/ShareConfirmDialog.vue',
    (d) => (d.answerAsync as (s: null) => Promise<void>)(null),
  )
  assert.deepEqual(toasts, ['errors.answerFailed'])
})

test('a failed answer to a file share confirmation is a toast', async () => {
  const toasts = await answerFails(
    'src/components/files/ShareConfirmDialog.vue',
    (d) => (d.answerAsync as (c: boolean) => Promise<void>)(false),
  )
  assert.deepEqual(toasts, ['errors.answerFailed'])
})

test('a failed answer to a sync rule confirmation is a toast', async () => {
  const toasts = await answerFails(
    'src/components/files/SyncRuleConfirmDialog.vue',
    (d) => (d.answerAsync as (c: boolean) => Promise<void>)(true),
    {
      useFiles: () => ({ sourcesAsync: async () => null }),
      imports: { '~/lib/files/syncRules': { placeLabel: () => '' } },
    },
  )
  assert.deepEqual(toasts, ['errors.answerFailed'])
})

test('a failed answer to the storage question of an agent is a toast', async () => {
  const toasts = await answerFails(
    'src/components/files/AgentPermissionDialog.vue',
    (d) => (d.answerAsync as (c: string) => Promise<void>)('deny'),
  )
  assert.deepEqual(toasts, ['errors.answerFailed'])
})

test('a failed answer to the folder chooser of an extension is a toast', async () => {
  const toasts = await answerFails(
    'src/components/extensions/EncryptedFolderChooser.vue',
    (d) =>
      (d.answer as (r: unknown, c: unknown) => void)(
        (d.shown as { value: unknown }).value,
        { kind: 'cancel' },
      ),
    { bindings: ['answer', 'shown'], watch },
  )
  assert.deepEqual(toasts, ['errors.answerFailed'])
})

test('a failed dismissal of the copy notice is a toast', async () => {
  const { toasts, ...globals } = failing()
  const notice = loadScriptSetup<{ onDismiss: () => Promise<void> }>(
    'src/components/sync/CopyNotice.vue',
    ['onDismiss'],
    {
      ...globals,
      autoImports: {
        useSync: () => ({
          syncStatusAsync: async () => ({ copyEnrolledAsMain: true }),
          copyNoticeDismissAsync: async () => {
            throw new Error('backend gone')
          },
        }),
      },
    },
  )
  await notice.onDismiss()
  assert.deepEqual(toasts, ['settings.admission.dismissFailed'])
})
