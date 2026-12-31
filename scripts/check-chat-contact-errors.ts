// Run with `node scripts/check-chat-contact-errors.ts`. Spec 072: the contact-conversation actions
// of the chat (open a contact's conversation, the notes, mute, delete, answer a request) and the
// list of those conversations show a failure as a toast; nothing else on the page shows it.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { computed, ref } from 'vue'
import { flush } from './lib/chat-state-harness.ts'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'

function sandbox(imports: Record<string, unknown>) {
  return (name: string) => {
    assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
    return imports[name]
  }
}

/** The real `useChatTab` whose every action fails with `boom`, and the toasts it showed. */
function chatTab() {
  const toasts: string[] = []
  const { useChatTab } = runComposable(
    composablePath('useChatTab'),
    sandbox({
      'vue-sonner': { toast: { error: (m: string) => toasts.push(m) } },
      '~/composables/useChatChoices': { respondChoiceAsync: assert.fail },
      '~/composables/useChatNavigation': { useChatNavigation: () => ({}) },
      '~/lib/actions/agentTools': { agentSafeMessages: assert.fail },
    }),
  )
  const { ui } = useChatTab({
    wmTab: {
      tabId: 'tab',
      registerActionHandler: () => () => {},
      registerCloseGuard: () => () => {},
    },
    runAction: async () => ({
      ok: false,
      code: 'failed',
      message: 'failed',
      error: new Error('boom'),
    }),
    errString: (e: unknown) => (e as Error).message,
    state: { threads: ref([]) },
    peer: {},
  })
  return { ui, toasts }
}

test('a failed contact-conversation action shows a toast', async () => {
  const { ui, toasts } = chatTab()
  ui.openDirect('contact')
  ui.openNotes()
  ui.mute('thread', true)
  ui.deletePeer('thread')
  ui.answerRequest('thread', 'accept')
  ui.answerRequest('thread', 'decline')
  await flush()
  assert.deepEqual(toasts, ['boom', 'boom', 'boom', 'boom', 'boom', 'boom'])
})

test('a list of contact conversations that cannot be read shows a toast', async () => {
  const toasts: string[] = []
  const { useConversations } = runComposable(
    composablePath('useConversations'),
    sandbox({
      '@tauri-apps/api/core': {
        invoke: async () => {
          throw new Error('vault closed')
        },
      },
      vue: { computed, ref },
      'vue-sonner': { toast: { error: (m: string) => toasts.push(m) } },
    }),
    {
      useContacts: () => ({ listAsync: async () => [] }),
      onVaultTablesChanged: () => {},
    },
  )
  const peers = useConversations((e: unknown) => (e as Error).message)
  await peers.refresh()
  assert.equal(peers.error.value, 'vault closed')
  assert.deepEqual(toasts, ['vault closed'])
})

test('a cause the chat names by a language key is shown as its text', () => {
  const texts: Record<string, string> = {
    'chat.error.a': 'A',
    'chat.file.b': 'B',
    'chat.share.noCard': 'No confirmed address',
  }
  const { errString } = runComposable(
    composablePath('useErrorString'),
    sandbox({
      '~/lib/agents/profiles': { profileErrorCode: () => null },
      '~/lib/cli-tools': {
        cliToolErrorCode: () => null,
        unavailableTool: () => null,
      },
      '~/lib/marketplace/errors': { reasonKey: () => null },
      '~/lib/providers/accountNames': { accountName: () => undefined },
    }),
    {
      useI18n: () => ({
        t: (key: string) => texts[key] ?? key,
        te: (key: string) => key in texts,
      }),
    },
  ).useErrorString()
  for (const [reason, text] of Object.entries(texts))
    assert.equal(errString({ kind: 'InvalidInput', reason }), text)
})

test('a delegate code that ends a run part way is worded with the account', () => {
  const { errString } = runComposable(
    composablePath('useErrorString'),
    sandbox({
      '~/lib/agents/profiles': { profileErrorCode: () => null },
      '~/lib/cli-tools': {
        cliToolErrorCode: () => null,
        unavailableTool: () => null,
      },
      '~/lib/marketplace/errors': { reasonKey: () => null },
      '~/lib/providers/accountNames': {
        accountName: (id: string) => (id === 'a-2' ? 'Abacus AI 2' : undefined),
      },
    }),
    {
      useI18n: () => ({
        t: (key: string, params?: { name?: string }) =>
          params?.name ? `${key} ${params.name}` : key,
        te: (key: string) => key === 'errors.delegate.credential_refused',
      }),
    },
  ).useErrorString()
  const lastError = ref<string | null>(null)
  const { useChatTranscript } = runComposable(
    composablePath('useChatTranscript'),
    sandbox({ '~/lib/chat/messageQueue': { NEW_CONVERSATION: 'new' } }),
  )
  const none = ref(null)
  const { applyError } = useChatTranscript(
    {},
    ref({}),
    ref('t'),
    ...[none, none, none, none, none, none, none],
    lastError,
    ...[none, new Map(), none, none],
    errString,
  )
  const reason = 'model error: delegate.credential_refused: abacusai: a-2'
  applyError({ threadId: 't', messageId: 'm', reason })
  assert.equal(
    lastError.value,
    'errors.delegate.credential_refused Abacus AI 2',
  )
  applyError({ threadId: 't', messageId: 'm', reason: 'model error: no' })
  assert.equal(lastError.value, 'model error: no')
})
