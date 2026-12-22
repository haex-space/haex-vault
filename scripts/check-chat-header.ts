// Part of `pnpm check:chat-state` (spec 072 FR-002a): the chat's header description — which buttons
// the open conversation puts into the window's header — and the commands its events stand for
// (`src/lib/chat/header.ts`).
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  chatHeader,
  chatHeaderCommand,
  type ChatHeaderState,
} from '../src/lib/chat/header.ts'
import { headerProblems } from '../src/lib/wm/headerChecks.ts'
import type { WmHeaderControl } from '../src/types/bindings/WmHeaderControl.ts'

/** A translation that shows its key, so a test sees which text a control carries. */
const t = (key: string) => key

const AGENT: ChatHeaderState = {
  sidebarVisible: true,
  agentOpen: true,
  busy: false,
  voiceSession: false,
  transcriptOpen: false,
  historyOpen: false,
}
const PEER: ChatHeaderState = { ...AGENT, agentOpen: false }

const ids = (controls: readonly WmHeaderControl[] | undefined) =>
  (controls ?? []).map((c) => c.id)
const find = (state: ChatHeaderState, id: string) =>
  chatHeader(state, t).end?.find((c) => c.id === id)

test('the agent has "Verlauf" and "Neue Sitzung" in the header, the pencil last', () => {
  const d = chatHeader(AGENT, t)
  assert.deepEqual(ids(d.start), ['sidebar'])
  assert.deepEqual(ids(d.end), ['history', 'new-session'])
  assert.equal(find(AGENT, 'new-session')?.label, 'chat.agent.newSession')
  assert.equal(find(AGENT, 'history')?.label, 'chat.agent.history')
})

test('a contact conversation keeps the pencil for a new conversation with a contact', () => {
  const d = chatHeader(PEER, t)
  assert.deepEqual(ids(d.end), ['new-conversation'])
  assert.equal(
    find(PEER, 'new-conversation')?.label,
    'chat.list.newConversation',
  )
})

test('a spoken session also has its transcript, pressed while it shows', () => {
  assert.equal(find(AGENT, 'transcript'), undefined)
  const voice = { ...AGENT, voiceSession: true }
  assert.deepEqual(ids(chatHeader(voice, t).end), [
    'transcript',
    'history',
    'new-session',
  ])
  const off = find(voice, 'transcript')
  assert.ok(off?.type === 'toggle')
  assert.equal(off.pressed, false)
  const on = find({ ...voice, transcriptOpen: true }, 'transcript')
  assert.ok(on?.type === 'toggle')
  assert.equal(on.pressed, true)
})

test('"Verlauf" is pressed while the list is open', () => {
  const closed = find(AGENT, 'history')
  assert.ok(closed?.type === 'toggle')
  assert.equal(closed.pressed, false)
  const open = find({ ...AGENT, historyOpen: true }, 'history')
  assert.ok(open?.type === 'toggle')
  assert.equal(open.pressed, true)
})

test('a new session waits while the agent answers', () => {
  assert.equal(find(AGENT, 'new-session')?.disabled, false)
  assert.equal(find({ ...AGENT, busy: true }, 'new-session')?.disabled, true)
  // The pencil of a contact conversation is not held up by the agent's turn.
  assert.equal(
    find({ ...PEER, busy: true }, 'new-conversation')?.disabled,
    undefined,
  )
})

test('the sidebar button is pressed while the sidebar shows, and never collapses', () => {
  const on = chatHeader(AGENT, t).start?.[0]
  assert.ok(on?.type === 'toggle')
  assert.equal(on.pressed, true)
  assert.equal(on.label, 'chat.sidebar.hide')
  assert.deepEqual(on.collapse, { form: 'keep' })
  const off = chatHeader({ ...AGENT, sidebarVisible: false }, t).start?.[0]
  assert.ok(off?.type === 'toggle')
  assert.equal(off.label, 'chat.sidebar.show')
})

test('the test ids of the hooks stay: chat-new, chat-history, chat-new-conversation', () => {
  assert.equal(find(AGENT, 'new-session')?.testId, 'chat-new')
  assert.equal(find(AGENT, 'history')?.testId, 'chat-history')
  assert.equal(find(PEER, 'new-conversation')?.testId, 'chat-new-conversation')
  assert.equal(
    find({ ...AGENT, voiceSession: true }, 'transcript')?.testId,
    'chat-agent-transcript',
  )
})

test('every description passes the header checks', () => {
  for (const state of [
    AGENT,
    PEER,
    { ...AGENT, voiceSession: true, transcriptOpen: true, historyOpen: true },
    { ...AGENT, busy: true, sidebarVisible: false },
  ])
    assert.deepEqual(headerProblems(chatHeader(state, t)), [])
})

test('events stand for the commands the buttons had', () => {
  const cmd = chatHeaderCommand
  assert.deepEqual(cmd({ id: 'sidebar', kind: 'toggle', value: false }), {
    kind: 'sidebar',
  })
  assert.deepEqual(cmd({ id: 'new-session', kind: 'click' }), {
    kind: 'newSession',
  })
  assert.deepEqual(cmd({ id: 'new-conversation', kind: 'click' }), {
    kind: 'newContact',
  })
  assert.deepEqual(cmd({ id: 'history', kind: 'toggle', value: true }), {
    kind: 'history',
  })
  assert.deepEqual(cmd({ id: 'transcript', kind: 'toggle', value: true }), {
    kind: 'transcript',
  })
  assert.equal(cmd({ id: 'new-session', kind: 'toggle', value: true }), null)
  assert.equal(cmd({ id: 'unknown', kind: 'click' }), null)
})

test('every text of the header exists in German and English', () => {
  const used = new Set<string>()
  const spy = (key: string) => {
    used.add(key)
    return key
  }
  for (const state of [AGENT, PEER, { ...AGENT, voiceSession: true }])
    chatHeader(state, spy)
  assert.ok(used.size >= 6, 'the header asked for its texts')
  for (const language of ['de', 'en']) {
    const messages: unknown = JSON.parse(
      readFileSync(
        new URL(`../src/i18n/locales/${language}.json`, import.meta.url),
        'utf8',
      ),
    )
    for (const key of used) {
      const text = key
        .split('.')
        .reduce<unknown>(
          (node, part) =>
            node && typeof node === 'object'
              ? (node as Record<string, unknown>)[part]
              : undefined,
          messages,
        )
      assert.equal(typeof text, 'string', `${language}: "${key}" is no text`)
    }
  }
})
