// Run with `pnpm check:files`. Issue #1336 (UI-1), rule haex-vault-ui-feedback: a file that cannot
// be read or listed shows its reason as a toast, never as a line inside the view; buttons that
// offer a way on (save, open with the system's app, load again) stay without a message line.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { reactive, watch } from 'vue'
import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

const flush = () => new Promise((resolve) => setTimeout(resolve, 0))

/** A failing read and the toasts it showed. */
function failing() {
  const toasts: string[] = []
  const fail = async () => {
    throw new Error('disk gone')
  }
  return {
    toasts,
    fail,
    sonner: {
      'vue-sonner': {
        toast: { error: (message: string) => toasts.push(message) },
      },
    },
    useErrorString: () => ({ errString: (e: unknown) => String(e) }),
  }
}

/** The template of `file`, to check that no message line is left in it. */
function template(file: string) {
  return readFileSync(file, 'utf8').split('<template>').slice(1).join('')
}

test('a long text whose file cannot be read is a toast', async () => {
  const { toasts, fail, sonner, useErrorString } = failing()
  const text = loadScriptSetup<{ toggle: () => Promise<void> }>(
    'src/components/chat/PeerMessageText.vue',
    ['toggle'],
    {
      props: { text: 'preview', file: { id: 'f1', size: 10 } },
      useErrorString,
      imports: {
        ...sonner,
        '~/lib/chat/longText': { textControl: () => ({ kind: 'toggle' }) },
        '~/lib/passwords/format': { formatFileSize: String },
      },
      autoImports: {
        useConversationCommands: () => ({ textAsync: fail }),
        nextTick: async () => {},
        onBeforeUnmount: () => {},
      },
    },
  )
  await text.toggle()
  assert.deepEqual(toasts, ['Error: disk gone'])
  assert.doesNotMatch(
    template('src/components/chat/PeerMessageText.vue'),
    /chat-peer-text-error/,
  )
})

test('a file the viewer cannot read is a toast', async () => {
  const { toasts, fail, sonner } = failing()
  loadScriptSetup('src/components/files/Viewer.vue', [], {
    props: {
      source: { kind: 'device' },
      entry: { name: 'notiz.txt', path: '/notiz.txt' },
      siblings: [],
    },
    imports: {
      ...sonner,
      '~/composables/useFiles': {
        asFilesError: () => ({ code: 'damaged' }),
      },
      '~/lib/passwords/format': { formatFileSize: String },
      '~/lib/files/viewerKind': { viewerKind: () => 'text' },
    },
    autoImports: {
      useFiles: () => ({ readTextAsync: fail, releaseAsync: fail }),
      useDeviceCapabilities: () => ({ isAndroid: false }),
      useWmTab: () => ({ tabId: 'tab' }),
      useTemplateRef: () => ({ value: null }),
    },
  })
  await flush()
  assert.deepEqual(toasts, ['files.error.damaged'])
  assert.doesNotMatch(
    template('src/components/files/Viewer.vue'),
    /\{\{ failed \}\}/,
  )
})

test('a chat attachment the viewer cannot read is a toast', async () => {
  const { toasts, fail, sonner, useErrorString } = failing()
  loadScriptSetup('src/components/chat/AttachmentViewer.vue', [], {
    props: { file: { id: 'a1', name: 'notiz.txt' } },
    useErrorString,
    imports: {
      ...sonner,
      '~/lib/files/viewerKind': { viewerKind: () => 'text' },
    },
    autoImports: {
      useConversationCommands: () => ({ readTextAsync: fail }),
      useFiles: () => ({ releaseAsync: fail }),
      useDeviceCapabilities: () => ({ isAndroid: false }),
      useWmTab: () => ({ tabId: 'tab' }),
      useTemplateRef: () => ({ value: null }),
    },
  })
  await flush()
  assert.deepEqual(toasts, ['Error: disk gone'])
  assert.doesNotMatch(
    template('src/components/chat/AttachmentViewer.vue'),
    /\{\{ failed \}\}/,
  )
})

test('a password attachment the viewer cannot read is a toast, its buttons stay', async () => {
  const { toasts, sonner, useErrorString } = failing()
  loadScriptSetup('src/components/passwords/AttachmentViewer.vue', [], {
    props: { attachment: { id: 'a1', fileName: 'notiz.txt', binaryHash: 'h' } },
    useErrorString,
    imports: {
      ...sonner,
      '~/lib/passwords/format': { fileKind: () => 'text' },
    },
    autoImports: {
      usePasswords: () => ({
        attachmentTextAsync: async () => {
          throw { kind: 'InvalidInput', reason: 'binary' }
        },
      }),
      useFiles: () => ({ releaseAsync: async () => {} }),
      useWmTab: () => ({ tabId: 'tab' }),
      useTemplateRef: () => ({ value: null }),
    },
  })
  await flush()
  assert.deepEqual(toasts, ['passwords.attachments.viewer.binary'])
  const markup = template('src/components/passwords/AttachmentViewer.vue')
  assert.doesNotMatch(markup, /\{\{ failed \}\}/)
  assert.match(markup, /passwords-attachment-viewer-failed-open-system/)
})

test('other devices and received shares that cannot be listed are a toast, the retry stays', async () => {
  const { toasts, fail, sonner } = failing()
  const fields = loadScriptSetup<{ mount: () => Promise<unknown[]> }>(
    'src/components/agents/FilesRightsFields.vue',
    [],
    {
      props: { modelValue: {} },
      imports: {
        ...sonner,
        '@tauri-apps/api/core': { invoke: fail },
        '~/composables/useVaultData': { onVaultTablesChanged: () => {} },
        '~/lib/files/registry': {
          isPeerStorage: () => false,
          isRemoteStorage: () => false,
        },
        '~/lib/files/contactName': {
          fileContactName: () => 'Contact',
        },
      },
      autoImports: {
        reactive,
        watch,
        useStorageOverview: () => ({ overview: { value: null } }),
      },
    },
  )
  await fields.mount()
  await flush()
  assert.deepEqual(toasts, ['mcpAgents.files.sourcesUnavailable'])
  const markup = template('src/components/agents/FilesRightsFields.vue')
  assert.doesNotMatch(markup, /sourcesUnavailable/)
  assert.match(markup, /retrySources/)
})
