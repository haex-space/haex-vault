// Run with `pnpm check:wm-state`. Which windows the desktop renders (spec 015 FR-013, research R8):
// a workspace switch hides the windows of the workspace left behind instead of unmounting them, so
// a running chat reply, a draft or an extension frame in them survives the switch. A window of
// another workspace whose tabs were never shown in this session costs nothing until it is shown.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  createWorkspace,
  openApp,
  switchWorkspace,
  windowsToRender,
} from '../src/lib/wm/layoutState.ts'
import { ALPHA, BETA, APPS, emptyState } from './lib/wm-fixtures.ts'

test('a window shown before a workspace switch stays rendered after it', () => {
  const state = emptyState()
  openApp(state, ALPHA.id, APPS)
  const [chat] = state.windows
  assert.ok(chat)
  const mounted = new Set(chat.tabs.map((tab) => tab.id))
  const other = createWorkspace(state, 'ws-other')
  switchWorkspace(state, other.id)
  openApp(state, BETA.id, APPS)

  const rendered = windowsToRender(state, (tabId) => mounted.has(tabId))

  assert.deepEqual(
    rendered.map((w) => w.id).sort(),
    state.windows.map((w) => w.id).sort(),
  )
})

test('a window of another workspace never shown is not rendered', () => {
  const state = emptyState()
  openApp(state, ALPHA.id, APPS)
  const other = createWorkspace(state, 'ws-other')
  switchWorkspace(state, other.id)
  openApp(state, BETA.id, APPS)
  const shown = state.windows.find((w) => w.workspaceId === other.id)
  assert.ok(shown)

  const rendered = windowsToRender(state, () => false)

  assert.deepEqual(
    rendered.map((w) => w.id),
    [shown.id],
  )
})
