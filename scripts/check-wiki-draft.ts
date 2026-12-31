// Part of `pnpm check:wiki` (spec 133, US2): what a draft starts from and how it is saved, so that no
// version is overwritten.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { createPinia, defineStore, setActivePinia } from 'pinia'
import * as vue from 'vue'

import * as draftModule from '../src/lib/wiki/draft.ts'
import {
  insertAt,
  isDirty,
  isOutdated,
  otherVersions,
  refreshDraft,
  saveOf,
  startDraft,
} from '../src/lib/wiki/draft.ts'
import type { WikiHead } from '../src/lib/wiki/types.ts'
import { runComposable } from './lib/composable-sandbox.ts'

const head = (id: string, own_text: string | null): WikiHead => ({
  id,
  at: '2026-12-30T10:00:00Z',
  author: { kind: 'user' },
  own_text,
  references: [],
  links: [],
  tags: [],
  properties: [],
})

test('a draft starts from the newest text and is unsaved once it differs', () => {
  const draft = startDraft([head('b', 'new'), head('a', 'old')])
  assert.equal(draft.text, 'new')
  assert.equal(isDirty(draft), false)
  draft.text = 'newer'
  assert.equal(isDirty(draft), true)
  assert.equal(startDraft([head('a', null)]).text, '')
})

test('a page that is read again keeps a changed text, and the note in any case', () => {
  const now = [head('b', 'y')]
  const noted = { ...startDraft([head('a', 'x')]), reason: 'why' }
  assert.deepEqual(refreshDraft(noted, now), {
    ...startDraft(now),
    reason: 'why',
  })
  const typed = { ...noted, text: 'mine' }
  assert.equal(refreshDraft(typed, now), typed)
})

test('the first text follows nothing, a later one the version it started from', () => {
  assert.deepEqual(saveOf(startDraft([]), []), { kind: 'save', parent: null })
  const heads = [head('a', 'x')]
  assert.deepEqual(saveOf(startDraft(heads), heads), {
    kind: 'save',
    parent: 'a',
  })
})

test('a change made meanwhile is not overwritten', () => {
  const draft = startDraft([head('a', 'x')])
  const now = [head('b', 'y')]
  assert.equal(isOutdated(draft, now), true)
  assert.deepEqual(saveOf(draft, now), { kind: 'save', parent: 'a' })
})

test('a conflict ends only between the versions the draft was started from', () => {
  const heads = [head('b', 'y'), head('a', 'x')]
  const draft = startDraft(heads)
  assert.deepEqual(saveOf(draft, heads), { kind: 'merge', heads: ['b', 'a'] })
  const third = [head('c', 'z'), ...heads]
  assert.equal(saveOf(draft, third).kind, 'save')
  const single = startDraft([head('a', 'x')])
  assert.equal(saveOf(single, heads).kind, 'save')
})

test('a draft for a page without text follows the text it got since, which is shown', () => {
  const draft = startDraft([])
  const heads = [head('a', 'x')]
  assert.deepEqual(saveOf(draft, heads), { kind: 'save', parent: 'a' })
  assert.deepEqual(otherVersions(draft, heads), heads)
  const two = [head('b', 'y'), ...heads]
  assert.deepEqual(saveOf(draft, two), { kind: 'merge', heads: ['b', 'a'] })
})

test('the other versions are all but the one the draft started from', () => {
  const heads = [head('b', 'y'), head('a', 'x')]
  assert.deepEqual(otherVersions(startDraft(heads), heads), [heads[1]])
  assert.deepEqual(otherVersions(startDraft([heads[0]!]), [heads[0]!]), [])
})

test('text is put where the cursor is', () => {
  assert.deepEqual(insertAt('ab', 'X', 1, 1), { text: 'aXb', cursor: 2 })
  assert.deepEqual(insertAt('abc', 'X', 1, 2), { text: 'aXc', cursor: 2 })
})

test('a draft that is being saved stays, and follows the page again afterwards', () => {
  const modules: Record<string, unknown> = {
    vue,
    pinia: { defineStore },
    '~/lib/wiki/draft': draftModule,
  }
  setActivePinia(createPinia())
  const { useWikiDraftsStore } = runComposable(
    fileURLToPath(new URL('../src/stores/wikiDrafts.ts', import.meta.url)),
    (name) => {
      assert.ok(Object.hasOwn(modules, name), `unexpected import: ${name}`)
      return modules[name]
    },
  )
  const drafts = useWikiDraftsStore()
  const conflict = [head('b', 'y'), head('a', 'x')]
  const merged = [head('c', 'y')]
  const saved = drafts.open('page', conflict)
  drafts.saving.add('page')
  assert.equal(drafts.open('page', merged), saved)
  assert.deepEqual(drafts.of('page').parents, ['b', 'a'])
  drafts.saving.delete('page')
  assert.deepEqual(drafts.open('page', merged).parents, ['c'])
})
