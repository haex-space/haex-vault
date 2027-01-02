// Part of `pnpm check:extensions` (spec 017, T046): "Neu laden" closes the frame session and opens a
// new one. Two reloads that overlap (a click and a bundle update, or two clicks) must end with one
// open session: every other session haex-vault opened for the tab is closed again.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import * as vue from 'vue'

import * as bridge from '../src/lib/extensions/bridge.ts'
import { flush } from './lib/chat-state-harness.ts'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'

/** The real `useExtensionFrame` over a backend that records frame sessions. The first close waits
 * until `releaseClose` runs, so a second reload can start meanwhile. */
function frameWithBackend() {
  const open = new Set<string>()
  let sessions = 0
  let releaseClose = () => {}
  const closeHeld = new Promise<void>((resolve) => {
    releaseClose = resolve
  })
  let held = false
  const invoke = async (command: string, args: { frame?: string }) => {
    if (command === 'extension_frame_open') {
      const frame = `session-${++sessions}`
      open.add(frame)
      return { frame, url: 'haex-extension://x/', dev: false }
    }
    if (command === 'extension_frame_close') {
      if (!held) {
        held = true
        await closeHeld
      }
      open.delete(args.frame ?? '')
    }
    return null
  }
  const imports: Record<string, unknown> = {
    vue,
    '@tauri-apps/api/core': { invoke },
    '@tauri-apps/api/event': { listen: async () => () => {} },
    'vue-sonner': { toast: { error: assert.fail } },
    '~/lib/extensions/devConsole': {},
    '~/lib/extensions/frameConsole': { forwardFrameWindowMessage: () => {} },
    '~/lib/actions/catalog': { ALL_ACTIONS: [] },
    '~/lib/extensions/bridge': bridge,
    '~/lib/extensions/agentFrames': {
      readyFrames: { gone: () => {}, ready: () => {} },
    },
    '~/lib/extensions/frameSessions': {
      frameSessions: { opened: () => {}, closed: () => {} },
    },
    '~/lib/extensions/mcpRelay': {},
    '~/lib/extensions/shim-protocol': {},
    '~/lib/extensions/frame-shim-channel': {
      createFrameShimChannel: () => ({
        close: () => {},
        start: () => {},
        post: () => {},
      }),
    },
    '~/lib/wm/keybindings': {
      detectPlatform: () => 'linux',
      embeddedShortcuts: () => [],
    },
    '#haex-ui/composables/useController': {
      controllerOperating: vue.ref(false),
    },
    '#haex-ui/lib/controller/scheme': {
      controllerScheme: vue.shallowRef({}),
    },
    '~/composables/useControllerSettings': {
      controllerAskedBy: vue.shallowRef(null),
    },
    '~/composables/useFrameConfirmDialog': {
      useFrameConfirmDialog: () => ({
        dialog: vue.ref(null),
        listenDialog: () => [],
      }),
    },
    '~/composables/useStorageRequests': { useFrameStorageDialog: () => ({}) },
    '~/lib/wm/navigation': { formatLocation: () => '/' },
    '~/composables/useErrorString': {
      useErrorString: () => ({ errString: String }),
    },
    '~/composables/useTabRouter': {
      useTabRouter: () => ({ route: { path: '/', query: {} } }),
    },
    '~/composables/useExtensionHeader': {
      useExtensionHeader: () => ({ clear: () => {}, reset: () => {} }),
    },
    '~/composables/useWmTab': { useWmTab: () => ({ tabId: 'tab' }) },
    '~/composables/useExtensionCloseGuard': {
      useExtensionCloseGuard: () => ({
        setUnsaved: () => {},
        takeKeep: () => false,
        unregister: () => {},
      }),
    },
  }
  const { useExtensionFrame } = runComposable(
    composablePath('useExtensionFrame'),
    (name: string) => {
      assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
      return imports[name]
    },
    {
      useWindowManagerStore: () => ({}),
      window: { addEventListener: () => {}, removeEventListener: () => {} },
    },
  )
  const frame = useExtensionFrame(vue.ref(null), 'extension')
  return { frame, open, releaseClose }
}

test('two overlapping reloads leave exactly one frame session open', async () => {
  const { frame, open, releaseClose } = frameWithBackend()
  await flush()
  assert.deepEqual([...open], ['session-1'])

  const first = frame.reloadAsync()
  const second = frame.reloadAsync()
  await flush()
  releaseClose()
  await Promise.all([first, second])
  await flush()

  assert.equal(open.size, 1, `open sessions: ${[...open].join(', ')}`)
  assert.equal(frame.src.value, 'haex-extension://x/#/')
})
