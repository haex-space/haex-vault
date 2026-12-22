import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'
import { MAX_TEXT } from '../src/lib/diagnosticLog.ts'
import {
  createRecorder,
  kindOf,
  type KeptToast,
  type RecorderDeps,
} from '../src/lib/messageHistory.ts'
import {
  compareNewestFirst,
  drainNewer,
  MAX_RETAINED_ENTRIES,
  mergeEntries,
  refreshCursor,
} from '../src/lib/messageHistoryList.ts'

const MESSAGE_HISTORY_SHEET = readFileSync(
  'src/components/settings/MessageHistorySheet.vue',
  'utf8',
)

test('copy does not report success after a failed clipboard write', () => {
  assert.doesNotMatch(MESSAGE_HISTORY_SHEET, /isSupported|useClipboard/)
  assert.match(
    MESSAGE_HISTORY_SHEET,
    /if \(!navigator\.clipboard\?\.writeText\) return copyLegacy\(text\)[\s\S]*?catch \{\s*return copyLegacy\(text\)/,
  )
  assert.match(
    MESSAGE_HISTORY_SHEET,
    /document\.execCommand\('copy'\)[\s\S]*?if \(!copied\) throw/,
  )
  assert.match(
    MESSAGE_HISTORY_SHEET,
    /await copyText\(plain\(props\.entry\)\)[\s\S]*?toast\.success/,
  )
})

interface Sent {
  sessionId: string
  toast: KeptToast
}

function setup(overrides: Partial<RecorderDeps> = {}) {
  let clock = 1_000_000
  let ids = 0
  const sent: Sent[] = []
  const recorder = createRecorder({
    now: () => clock,
    newId: () => `entry-${++ids}`,
    origin: () => 'Passwörter',
    extensionName: (id) => (id === 'mail-ext' ? 'Mail' : undefined),
    send: (sessionId, toast) => sent.push({ sessionId, toast: { ...toast } }),
    ...overrides,
  })
  recorder.setSession('token-1')
  return {
    recorder,
    sent,
    advance: (ms: number) => {
      clock += ms
    },
    last: () => sent.at(-1)?.toast,
  }
}

test('the types of the toast library map to four kinds', () => {
  assert.equal(kindOf('error'), 'error')
  assert.equal(kindOf('warning'), 'warning')
  assert.equal(kindOf('success'), 'success')
  for (const type of [
    'info',
    'default',
    'normal',
    'message',
    'action',
    undefined,
  ])
    assert.equal(kindOf(type), 'info', String(type))
})

test('a shown toast is sent with the session token, its kind, texts, origin and time', () => {
  const { recorder, sent, last } = setup()
  recorder.seen({
    id: 1,
    type: 'success',
    title: 'Gespeichert',
    description: 'Eintrag',
  })
  assert.equal(sent.length, 1)
  assert.equal(sent[0]!.sessionId, 'token-1')
  assert.deepEqual(last(), {
    id: 'entry-1',
    kind: 'success',
    title: 'Gespeichert',
    description: 'Eintrag',
    origin: 'Passwörter',
    firstAt: 1_000_000,
    lastAt: 1_000_000,
    repeats: 1,
  })
})

test('a loading toast is written only when it turns into another type', () => {
  const { recorder, sent, advance, last } = setup()
  recorder.seen({ id: 'import', type: 'loading', title: 'Importiere…' })
  assert.equal(sent.length, 0, 'not while loading')
  advance(3_000)
  recorder.seen({ id: 'import', type: 'error', title: 'Import fehlgeschlagen' })
  assert.equal(sent.length, 1)
  assert.equal(last()!.kind, 'error')
  assert.equal(last()!.title, 'Import fehlgeschlagen')
  assert.equal(last()!.firstAt, 1_000_000, 'the first sight is its start')
  assert.equal(last()!.lastAt, 1_003_000)
})

test('a toast dismissed while loading is written as info', () => {
  const { recorder, sent, last } = setup()
  recorder.seen({ id: 'sync', type: 'loading', title: 'Synchronisiere…' })
  recorder.dismissed('sync')
  assert.equal(sent.length, 1)
  assert.equal(last()!.kind, 'info')
  assert.equal(last()!.title, 'Synchronisiere…')
  recorder.dismissed('sync')
  assert.equal(sent.length, 1, 'a second dismissal sends nothing')
})

test('a string title is kept, a function is called once, anything else is [component]', () => {
  const { recorder, sent, last } = setup()
  let calls = 0
  const title = () => {
    calls += 1
    return 'Aus einer Funktion'
  }
  recorder.seen({ id: 1, type: 'info', title })
  recorder.seen({ id: 1, type: 'info', title })
  assert.equal(calls, 1)
  assert.equal(last()!.title, 'Aus einer Funktion')
  recorder.seen({ id: 2, type: 'info', title: { render: () => null } })
  assert.equal(last()!.title, '[component]')
  recorder.seen({ id: 3, type: 'info', title: () => ({ render: () => null }) })
  assert.equal(last()!.title, '[component]')
  recorder.seen({
    id: 4,
    type: 'info',
    title: 'x',
    description: () => 'beschrieben',
  })
  assert.equal(last()!.description, 'beschrieben')
  assert.equal(sent.length, 4)
})

test('the same toast id gives the same entry id when it changes', () => {
  const { recorder, sent, advance } = setup()
  recorder.seen({ id: 7, type: 'info', title: 'Lade' })
  recorder.seen({ id: 7, type: 'info', title: 'Lade' })
  assert.equal(sent.length, 1, 'an unchanged toast is not sent again')
  advance(20_000)
  recorder.seen({ id: 7, type: 'success', title: 'Geladen' })
  assert.equal(sent.length, 2)
  assert.equal(sent[1]!.toast.id, sent[0]!.toast.id)
  assert.equal(sent[1]!.toast.lastAt, 1_020_000)
})

test('a changed toast becomes the repeat target when it is now the newest', () => {
  const { recorder, last, advance } = setup()
  recorder.seen({ id: 'a', type: 'info', title: 'A' })
  recorder.seen({ id: 'b', type: 'info', title: 'B' })
  advance(1_000)
  recorder.seen({ id: 'a', type: 'info', title: 'A updated' })
  const updatedId = last()!.id
  recorder.seen({ id: 'c', type: 'info', title: 'A updated' })
  assert.equal(last()!.id, updatedId)
  assert.equal(last()!.repeats, 2)
})

test('the same toast again within 10 seconds raises the repeats; later it is a new entry', () => {
  const { recorder, sent, advance, last } = setup()
  recorder.seen({
    id: 1,
    type: 'error',
    title: 'Fehler',
    description: 'kaputt',
  })
  advance(4_000)
  recorder.seen({
    id: 2,
    type: 'error',
    title: 'Fehler',
    description: 'kaputt',
  })
  assert.equal(sent.length, 2)
  assert.equal(last()!.id, 'entry-1')
  assert.equal(last()!.repeats, 2)
  assert.equal(last()!.lastAt, 1_004_000)
  advance(10_000)
  recorder.seen({
    id: 3,
    type: 'error',
    title: 'Fehler',
    description: 'kaputt',
  })
  assert.equal(last()!.repeats, 3, 'within 10 s of the last repeat')
  advance(10_001)
  recorder.seen({
    id: 4,
    type: 'error',
    title: 'Fehler',
    description: 'kaputt',
  })
  assert.equal(last()!.id, 'entry-2')
  assert.equal(last()!.repeats, 1)
  recorder.seen({
    id: 5,
    type: 'warning',
    title: 'Fehler',
    description: 'kaputt',
  })
  assert.equal(last()!.id, 'entry-3', 'another kind is another entry')
})

test('an id of the extension host names the extension as the origin', () => {
  const { recorder, last } = setup()
  recorder.seen({
    id: 'ext:mail-ext:new-mail',
    type: 'normal',
    title: 'Neue Mail',
  })
  assert.equal(last()!.origin, 'Mail')
  recorder.seen({ id: 'ext:gone-ext:abc', type: 'normal', title: 'Hallo' })
  assert.equal(
    last()!.origin,
    'gone-ext',
    'an unknown extension is named by its id',
  )
})

test('identical extension toasts from different origins stay separate', () => {
  const { recorder, sent } = setup()
  recorder.seen({
    id: 'ext:mail-ext:first',
    type: 'info',
    title: 'New item',
  })
  recorder.seen({
    id: 'ext:calendar-ext:first',
    type: 'info',
    title: 'New item',
  })
  assert.equal(sent.length, 2)
  assert.deepEqual(
    sent.map(({ toast }) => [toast.id, toast.origin, toast.repeats]),
    [
      ['entry-1', 'Mail', 1],
      ['entry-2', 'calendar-ext', 1],
    ],
  )
})

test('a text over the limit is cut like a message of the log', () => {
  const { recorder, last } = setup()
  recorder.seen({
    id: 1,
    type: 'error',
    title: 'a'.repeat(MAX_TEXT + 10),
    description: 'b'.repeat(MAX_TEXT * 2),
  })
  assert.ok(last()!.title.length < MAX_TEXT + 10)
  assert.ok(last()!.title.endsWith('[cut]'))
  assert.ok(last()!.description!.endsWith('[cut]'))
})

test('nothing is sent without a session, and a toast seen before the unlock never is', () => {
  const { recorder, sent } = setup()
  recorder.setSession(null)
  recorder.seen({
    id: 'wrong-passphrase',
    type: 'error',
    title: 'Falsches Passwort',
  })
  recorder.seen({ id: 'opening', type: 'loading', title: 'Öffne…' })
  assert.equal(sent.length, 0)
  recorder.setSession('token-2')
  recorder.seen({
    id: 'wrong-passphrase',
    type: 'error',
    title: 'Falsches Passwort',
  })
  recorder.seen({ id: 'opening', type: 'success', title: 'Geöffnet' })
  recorder.dismissed('opening')
  assert.equal(sent.length, 0, 'toasts of before the unlock stay out')
  recorder.seen({ id: 'after', type: 'info', title: 'Danach' })
  assert.deepEqual(
    sent.map((s) => [s.sessionId, s.toast.title]),
    [['token-2', 'Danach']],
  )
})

test('a dismissed toast id shown again later is a new entry', () => {
  const { recorder, advance, last } = setup()
  recorder.seen({ id: 'fixed', type: 'error', title: 'Laden fehlgeschlagen' })
  recorder.dismissed('fixed')
  advance(60_000)
  recorder.seen({ id: 'fixed', type: 'error', title: 'Laden fehlgeschlagen' })
  assert.equal(last()!.id, 'entry-2')
})

const entry = (source: string, key: string, at: number) => ({ source, key, at })

test('the list orders by time, then source, then key, the greater first', () => {
  const sorted = [
    entry('toast', 'a', 10),
    entry('log', 'z', 20),
    entry('toast', 'b', 20),
    entry('toast', 'a', 20),
    entry('extension', 'k', 20),
  ].sort(compareNewestFirst)
  assert.deepEqual(
    sorted.map((e) => `${e.at}/${e.source}/${e.key}`),
    ['20/toast/b', '20/toast/a', '20/log/z', '20/extension/k', '10/toast/a'],
  )
})

test('a merge replaces an entry of the same source and key and keeps the order', () => {
  const list = [entry('toast', 'a', 30), entry('log', 'x', 20)]
  const changed = { ...entry('toast', 'a', 50), title: 'changed' }
  const merged = mergeEntries<ReturnType<typeof entry> & { title?: string }>(
    list,
    [changed, entry('log', 'x', 20), entry('extension', '7', 40)],
  )
  assert.deepEqual(
    merged.map((e) => `${e.source}/${e.key}/${e.at}`),
    ['toast/a/50', 'extension/7/40', 'log/x/20'],
  )
  assert.equal(merged[0]!.title, 'changed')
})

test('a merge keeps the newest 500 toasts and preserves other sources', () => {
  const toasts = Array.from({ length: MAX_RETAINED_ENTRIES }, (_, at) =>
    entry('toast', `toast-${at}`, at),
  )
  const merged = mergeEntries(toasts, [
    entry('toast', 'newest', MAX_RETAINED_ENTRIES),
    entry('log', 'log-entry', MAX_RETAINED_ENTRIES + 1),
  ])
  const retainedToasts = merged.filter((item) => item.source === 'toast')
  assert.equal(retainedToasts.length, MAX_RETAINED_ENTRIES)
  assert.equal(retainedToasts[0]!.key, 'newest')
  assert.equal(
    retainedToasts.some((item) => item.key === 'toast-0'),
    false,
  )
  assert.equal(
    merged.some((item) => item.key === 'log-entry'),
    true,
  )
})

test('a refresh starts 30 seconds before the newest entry, before every entry of that time', () => {
  assert.deepEqual(refreshCursor(entry('toast', 'a', 100_000)), {
    at: 70_000,
    source: '',
    key: '',
  })
})

test('draining reads page after page until no more remain', async () => {
  const all = Array.from({ length: 450 }, (_, n) =>
    entry('log', `k${n}`, 1_000 + n),
  )
  const cursors: number[] = []
  const found = await drainNewer(
    async (cursor) => {
      cursors.push(cursor.at)
      const after = all.filter((e) => compareNewestFirst(e, cursor) < 0)
      return { entries: after.slice(0, 200), more: after.length > 200 }
    },
    { at: 0, source: '', key: '' },
  )
  assert.equal(found?.length, 450, 'none missing')
  assert.equal(new Set(found!.map((e) => e.key)).size, 450, 'none twice')
  assert.deepEqual(cursors, [0, 1_199, 1_399])
})

test('draining gives up above 1 000 entries so the page loads the newest again', async () => {
  let reads = 0
  const found = await drainNewer(
    async () => {
      reads += 1
      return {
        entries: Array.from({ length: 200 }, (_, n) =>
          entry('log', `${reads}-${n}`, reads * 1_000 + n),
        ),
        more: true,
      }
    },
    { at: 0, source: '', key: '' },
  )
  assert.equal(found, null)
  assert.equal(reads, 6)
})

test('no action records, clears or opens a ticket of the message history (T043)', () => {
  // An agent only acts through the catalog and its handlers. It reads the page like any other one.
  const handlers = readdirSync('src/stores').filter((name) =>
    /ActionHandlers\.ts$/.test(name),
  )
  assert.ok(handlers.length > 5, `found only ${handlers.join(', ')}`)
  const calling = handlers.filter((name) =>
    /message_history_/.test(readFileSync(`src/stores/${name}`, 'utf8')),
  )
  assert.deepEqual(calling, [], 'an action handler calls a history command')

  const named = ALL_ACTIONS.filter((action) =>
    /message.?history|ticket\.(draft|open)/i.test(action.id),
  ).map((action) => action.id)
  assert.deepEqual(named, [], 'the catalog has an action on the history')

  // The history is one of the kinds "Daten auf diesem Gerät" can delete.
  for (const id of [
    'settings.localData.clear',
    'settings.localData.clearAll',
  ]) {
    const action = ALL_ACTIONS.find((candidate) => candidate.id === id)
    assert.ok(action, `${id} is not in the catalog`)
    assert.equal(action.agentCallable, false, `an agent can call ${id}`)
  }
})
