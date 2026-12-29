// Run with `pnpm check:files`. Issue #1336 (UI-2), rule
// haex-vault-ui-feedback: a confirmation closes as soon as it is answered, so an answer that does
// not reach the backend shows as a toast; otherwise the person believes it answered while the
// backend waits for it. The same holds for dismissing the copy notice.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { computed, reactive, shallowRef, watch } from 'vue'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

/** The doubles every case shares: an `invoke` that fails, and the toasts shown. */
function failing() {
  const toasts: string[] = []
  const listeners: Record<string, (event: { payload: unknown }) => void> = {}
  const listen = async (
    event: string,
    listener: (event: { payload: unknown }) => void,
  ) => {
    listeners[event] = listener
    return () => {}
  }
  return {
    toasts,
    listeners,
    imports: {
      '@tauri-apps/api/core': {
        invoke: async () => {
          throw new Error('backend gone')
        },
      },
      '@tauri-apps/api/event': { listen },
      'vue-sonner': {
        toast: { error: (message: string) => toasts.push(message) },
      },
    },
    useErrorString: () => ({ errString: (e: unknown) => String(e) }),
  }
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0))

const request = {
  requestId: 'r1',
  agentId: 'builtin',
  kind: 'storage',
  folders: [],
  options: [],
}

/** The real queues of the confirmations, listening through the double of `imports`. */
function consentQueues(imports: Record<string, unknown>) {
  return runComposable(
    composablePath('useConsentQueue'),
    (specifier) => imports[specifier],
    { computed, shallowRef, onBeforeUnmount: () => {} },
  )
}

const consentQueue = (imports: Record<string, unknown>) =>
  consentQueues(imports).useConsentQueue

/** Loads a queue-based confirmation, puts one request in line and answers it with `answer`. */
async function answerFails(
  file: string,
  answer: (bindings: Record<string, unknown>) => unknown,
  extra: { bindings?: string[]; imports?: Record<string, unknown> } & Record<
    string,
    unknown
  > = {},
) {
  const { toasts, listeners, imports, ...globals } = failing()
  const { bindings = ['answerAsync'], imports: more, ...autoImports } = extra
  const dialog = loadScriptSetup<Record<string, unknown>>(file, bindings, {
    ...globals,
    imports: { ...imports, ...more },
    autoImports: {
      reactive,
      useConsentQueue: consentQueue(imports),
      ...autoImports,
    },
  })
  await flush()
  if (dialog.queue) (dialog.queue as { value: unknown[] }).value = [request]
  else
    for (const [event, listener] of Object.entries(listeners))
      if (event !== 'consent-question-closed') listener({ payload: request })
  await answer(dialog)
  await flush()
  return toasts
}

test('a question leaves the queue when nobody waits for it any more', async () => {
  const { listeners, imports } = failing()
  const { current } = consentQueue(imports)('asked')
  await flush()
  listeners.asked!({ payload: request })
  listeners.asked!({ payload: { ...request, requestId: 'r2' } })
  assert.equal(current.value.requestId, 'r1', 'the oldest first')
  listeners['consent-question-closed']!({ payload: 'r1' })
  assert.equal(
    current.value,
    undefined,
    'the next one does not slip under a click on the first',
  )
  await new Promise((resolve) => setTimeout(resolve, 700))
  assert.equal(current.value.requestId, 'r2')
  listeners['consent-question-closed']!({ payload: 'r2' })
  assert.equal(current.value, undefined)
})

test('the agent gets its actions only when every dialog hears its questions', async () => {
  const without = async (broken: string) => {
    const { listeners, imports } = failing()
    const real = imports['@tauri-apps/api/event'].listen
    imports['@tauri-apps/api/event'].listen = async (event, listener) => {
      if (event === broken) throw new Error('no listener')
      return real(event, listener)
    }
    const { useConsentQueue, consentQueuesReadyAsync } = consentQueues(imports)
    useConsentQueue('first')
    useConsentQueue('second')
    return [await consentQueuesReadyAsync(), Object.keys(listeners).sort()]
  }
  const closed = 'consent-question-closed'
  assert.deepEqual(await without('nothing'), [
    true,
    [closed, 'first', 'second'],
  ])
  assert.deepEqual(await without('second'), [false, [closed, 'first']])
  // It still hears the questions; one may stay until it is answered.
  assert.deepEqual(await without(closed), [true, ['first', 'second']])
})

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
    { bindings: ['queue', 'answer', 'shown'], watch },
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
