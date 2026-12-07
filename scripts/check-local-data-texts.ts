// `pnpm check:local-data` (spec 112 FR-005, FR-008): every kind of the registry has its texts in both
// languages, so a kind that is added without them fails here and not in front of a person.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { searchSettings } from '../src/lib/settings/search.ts'

// The kinds of the app are listed in `registry.rs` as `kind("id", Scope, Class)`; the page needs a
// name and a purpose for each, and the loss of a clearable one or the reason of a protected one,
// in both languages (FR-005, FR-008).
const REGISTRY = readFileSync('src-tauri/src/local_data/registry.rs', 'utf8')
const KIND_LINE =
  /^\s*kind\("([a-z-]+)",\s*(Vault|Shared),\s*(Clearable|Protected)\),?$/gm

function registryKinds(): { id: string; clearable: boolean }[] {
  return [...REGISTRY.matchAll(KIND_LINE)].map((match) => ({
    id: match[1]!,
    clearable: match[3] === 'Clearable',
  }))
}

function localeTexts(locale: 'en' | 'de'): Record<string, unknown> {
  const json = JSON.parse(
    readFileSync(`src/i18n/locales/${locale}.json`, 'utf8'),
  )
  return json.settings.localData as Record<string, unknown>
}

test('the registry has been read: the check below is not empty', () => {
  const kinds = registryKinds()
  assert.ok(kinds.length >= 20, `${kinds.length} kinds read from registry.rs`)
  assert.ok(kinds.some((k) => k.id === 'other-files'))
})

test('every kind has its texts in German and English', () => {
  for (const locale of ['en', 'de'] as const) {
    const texts = localeTexts(locale)
    const kinds = texts.kinds as Record<string, Record<string, string>>
    const missing: string[] = []
    for (const { id, clearable } of registryKinds()) {
      const needed = ['name', 'purpose', clearable ? 'loss' : 'reason']
      for (const part of needed) {
        if (!kinds[id]?.[part]) missing.push(`${locale}: ${id}.${part}`)
      }
    }
    assert.deepEqual(missing, [])
    const extension = [
      'extensionName',
      'extensionPurpose',
      'extensionLoss',
      'extensionReason',
      'sharedWarning',
      'clearable',
      'protected',
      'shared',
    ].filter((key) => typeof texts[key] !== 'string' || texts[key] === '')
    assert.deepEqual(extension, [], locale)
  }
})

// SC-002: a person looking for what takes space, or for the log or the cache, finds the page.
test('the page is found in the settings search by what a person looks for', () => {
  const tree = JSON.parse(readFileSync('src/i18n/locales/de.json', 'utf8'))
  const t = (key: string): string => {
    let node: unknown = tree
    for (const part of key.split('.')) {
      node = (node as Record<string, unknown> | undefined)?.[part]
    }
    if (typeof node !== 'string') throw new Error(`missing de key ${key}`)
    return node
  }
  for (const query of ['speicher', 'löschen', 'protokoll', 'cache', 'platz']) {
    assert.ok(
      searchSettings(query, t).some(
        (hit) => hit.path === '/general/local-data',
      ),
      query,
    )
  }
  assert.equal(
    searchSettings('daten auf diesem gerät', t)[0]?.path,
    '/general/local-data',
  )
})
