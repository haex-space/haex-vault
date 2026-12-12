// Part of `pnpm check:wm-navigation` (spec 020-tab-navigation): the real `createWmNavigation` with
// its real handler registry and action runner, so the wiring between opening an app and waiting for
// its tab-bound handler is checked as the store does it, not through a harness double.
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { test } from 'node:test'
import { reactive } from 'vue'

import * as catalog from '../src/lib/actions/catalog.ts'
import * as handlers from '../src/lib/actions/handlers.ts'
import * as runner from '../src/lib/actions/runner.ts'
import type { AppDefinition } from '../src/lib/wm/apps.ts'
import * as navigation from '../src/lib/wm/navigation.ts'
import * as tabNavigation from '../src/lib/wm/tabNavigation.ts'
import * as wmTabHeader from '../src/stores/wmTabHeader.ts'
import { runComposable } from './lib/composable-sandbox.ts'
import { emptyState } from './lib/wm-fixtures.ts'

const CHAT: AppDefinition = {
  id: 'system.chat',
  titleKey: 'test.chat',
  icon: 'lucide:message-circle',
  defaultSize: { width: 600, height: 400 },
  minSize: { width: 300, height: 200 },
  multiInstance: true,
}

const imports: Record<string, unknown> = {
  vue: { reactive },
  '~/lib/actions/catalog': catalog,
  '~/lib/actions/handlers': handlers,
  '~/lib/actions/runner': runner,
  '~/lib/wm/navigation': navigation,
  '~/lib/wm/tabNavigation': tabNavigation,
  '~/stores/wmTabHeader': wmTabHeader,
}

const { createWmNavigation } = runComposable(
  resolve(import.meta.dirname, '../src/stores/wmNavigation.ts'),
  (name: string) => {
    assert.ok(Object.hasOwn(imports, name), `unexpected import: ${name}`)
    return imports[name]
  },
)

/** The store's navigation with an `openApp` that opens a chat tab and lets it register its
 * `chat.conversation.new` handler a tick later, as a mounting app instance does. */
function store() {
  const state = reactive(emptyState())
  const answered: string[] = []
  const nav = createWmNavigation({
    state,
    titleOverrideOf: () => null,
    clearTitleOverride: () => {},
    flushTabHeader: () => {},
    openApp: (appId: string) => {
      const { tabId, created } = tabNavigation.openAppAt(
        state,
        nav.histories,
        appId,
        null,
        [CHAT],
      )
      if (tabId && created) setTimeout(() => mount(tabId), 0)
      return tabId
    },
  })
  const mount = (tabId: string) =>
    nav.registerTabActionHandler(tabId, 'chat.conversation.new', () => {
      answered.push(tabId)
      return { done: true }
    })
  return { state, nav, answered, mount }
}

test('a tab action without an open app opens it and waits for the new tab', async () => {
  const { nav, answered, state } = store()
  const outcome = await nav.runAction('chat.conversation.new')
  assert.deepEqual(outcome, { ok: true, result: { done: true } })
  const tabId = state.windows[0]?.tabs[0]?.id
  assert.ok(tabId)
  assert.deepEqual(answered, [tabId])
})

test('a tab action from one instance is answered by that instance, not another', async () => {
  const { nav, answered, state, mount } = store()
  const a = tabNavigation.openAppAt(state, nav.histories, CHAT.id, null, [CHAT])
  const b = tabNavigation.openAppAt(state, nav.histories, CHAT.id, null, [CHAT])
  assert.ok(a.tabId && b.tabId && a.tabId !== b.tabId)
  mount(b.tabId)
  mount(a.tabId)
  await nav.runAction('chat.conversation.new', {}, { kind: 'user' }, a.tabId)
  await nav.runAction('chat.conversation.new', {}, { kind: 'user' }, b.tabId)
  assert.deepEqual(answered, [a.tabId, b.tabId])
})
